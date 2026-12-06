//! Live detection boxes (`GET /api/v3/monitors/{monitor_id}/detections`).
//!
//! A zm-next worker reports each detection with boxes in pixels of the frame
//! it analysed, which is often a sub stream and not the video a browser is
//! showing. This turns each report into fractions of that frame (0 to 1), so
//! a client can draw the boxes over the main stream, the sub stream or a
//! recording without knowing which one was analysed.
//!
//! Nothing is stored. The ingest task publishes here as events arrive, and
//! only while someone is subscribed.

use serde::Serialize;
use tokio::sync::broadcast;
use utoipa::ToSchema;

use crate::service::zmnext::detail::DetectionDetail;

/// One box, as fractions of the analysed frame.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct LiveBox {
    /// The object's class. Absent for a motion region.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// 0 to 1. Absent for a motion region.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    /// Left edge, 0 (left of the frame) to 1 (right).
    pub x: f32,
    /// Top edge, 0 (top of the frame) to 1 (bottom).
    pub y: f32,
    /// Width, as a fraction of the frame's width.
    pub w: f32,
    /// Height, as a fraction of the frame's height.
    pub h: f32,
    /// The tracker's id for this object, when the pipeline has a tracker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_id: Option<i64>,
    /// Names of the zones the box falls in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<String>,
}

/// The boxes found in one analysed frame.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct LiveDetections {
    pub monitor_id: u32,
    /// `detection` (objects) or `motion` (regions that moved).
    pub kind: String,
    /// When the worker reported it, in microseconds since the Unix epoch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_us: Option<u64>,
    /// The analysed frame's own timestamp, in microseconds on that stream's
    /// clock. Two streams of one camera do not share a clock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pts_us: Option<i64>,
    /// Which of the camera's streams was analysed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_id: Option<u32>,
    /// Width of the analysed frame in pixels, should a client want them back.
    pub frame_w: u32,
    /// Height of the analysed frame in pixels.
    pub frame_h: u32,
    pub boxes: Vec<LiveBox>,
}

/// A worker's detection or motion report as fractions of its frame. `None`
/// when the report does not say what size its frame was (a zm-next older
/// than `frame_w`/`frame_h`), because the boxes then can't be placed on any
/// other frame.
pub fn normalise(
    monitor_id: u32,
    detail: &DetectionDetail,
    time_us: Option<u64>,
) -> Option<LiveDetections> {
    let (frame_w, frame_h) = (detail.frame_w?, detail.frame_h?);
    if frame_w == 0 || frame_h == 0 {
        return None;
    }
    let (fw, fh) = (frame_w as f32, frame_h as f32);
    let fraction = |[x, y, w, h]: [f32; 4]| {
        // Keep the box inside the frame: a detector can run a pixel over.
        let x0 = (x / fw).clamp(0.0, 1.0);
        let y0 = (y / fh).clamp(0.0, 1.0);
        let x1 = ((x + w) / fw).clamp(0.0, 1.0);
        let y1 = ((y + h) / fh).clamp(0.0, 1.0);
        [x0, y0, x1 - x0, y1 - y0]
    };
    let mut boxes: Vec<LiveBox> = detail
        .objects
        .iter()
        .map(|o| {
            let [x, y, w, h] = fraction(o.rect());
            LiveBox {
                label: Some(o.label.clone()).filter(|l| !l.is_empty()),
                confidence: Some(o.confidence),
                x,
                y,
                w,
                h,
                track_id: o.track_id,
                zones: o.zones.clone(),
            }
        })
        .collect();
    boxes.extend(detail.regions.iter().map(|r| {
        let [x, y, w, h] = fraction(*r);
        LiveBox {
            label: None,
            confidence: None,
            x,
            y,
            w,
            h,
            track_id: None,
            zones: Vec::new(),
        }
    }));
    let kind = match detail.kind.as_deref() {
        Some("motion") | Some("zone_motion") => "motion",
        _ => "detection",
    };
    Some(LiveDetections {
        monitor_id,
        kind: kind.to_string(),
        time_us,
        pts_us: detail.frame_pts_us,
        stream_id: detail.stream_id,
        frame_w,
        frame_h,
        boxes,
    })
}

/// Fan-out of live detections to the subscribed streams.
#[derive(Debug)]
pub struct DetectionHub {
    tx: broadcast::Sender<std::sync::Arc<LiveDetections>>,
}

impl Default for DetectionHub {
    fn default() -> Self {
        Self {
            tx: broadcast::channel(256).0,
        }
    }
}

impl DetectionHub {
    pub fn subscribe(&self) -> broadcast::Receiver<std::sync::Arc<LiveDetections>> {
        self.tx.subscribe()
    }

    /// Whether anyone is listening. The ingest task checks before it builds
    /// a message, since a detector reports many times a second.
    pub fn has_subscribers(&self) -> bool {
        self.tx.receiver_count() > 0
    }

    pub fn publish(&self, detections: LiveDetections) {
        // No subscribers is not an error.
        let _ = self.tx.send(std::sync::Arc::new(detections));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The event `decode_detect` sends: boxes in pixels of a 640x360 sub
    /// stream. Scaled to fractions, they fit any other stream of the camera.
    #[test]
    fn boxes_become_fractions_of_the_analysed_frame() {
        let detail = DetectionDetail::parse(
            r#"{"type":"detection","stream_id":1,"pts_usec":123,"frame_w":640,"frame_h":360,
                "detections":[{"label":"person","confidence":0.9,"bbox":[320,90,160,180],
                               "class_id":0,"zones":["Drive"]}]}"#,
        )
        .unwrap();
        let live = normalise(7, &detail, Some(1_000)).expect("frame size known");
        assert_eq!(live.monitor_id, 7);
        assert_eq!(live.kind, "detection");
        assert_eq!(live.pts_us, Some(123));
        assert_eq!(live.stream_id, Some(1));
        assert_eq!((live.frame_w, live.frame_h), (640, 360));
        let b = &live.boxes[0];
        assert_eq!(b.label.as_deref(), Some("person"));
        assert_eq!((b.x, b.y, b.w, b.h), (0.5, 0.25, 0.25, 0.5));
        assert_eq!(b.zones, ["Drive"]);
    }

    #[test]
    fn motion_regions_are_boxes_without_a_label() {
        let detail = DetectionDetail::parse(
            r#"{"type":"motion","stream_id":0,"pts_usec":5,"frame_w":100,"frame_h":50,
                "regions":[[10,5,20,10]],"zones":["Drive"]}"#,
        )
        .unwrap();
        let live = normalise(7, &detail, None).unwrap();
        assert_eq!(live.kind, "motion");
        let b = &live.boxes[0];
        for (got, want) in [(b.x, 0.1), (b.y, 0.1), (b.w, 0.2), (b.h, 0.2)] {
            assert!((got - want).abs() < 1e-6, "{got} is not {want}");
        }
        assert!(b.label.is_none() && b.confidence.is_none());
    }

    #[test]
    fn a_box_past_the_edge_is_cut_to_the_frame() {
        let detail = DetectionDetail::parse(
            r#"{"frame_w":100,"frame_h":100,"detections":[{"label":"car","bbox":[90,-10,20,30]}]}"#,
        )
        .unwrap();
        let b = &normalise(1, &detail, None).unwrap().boxes[0];
        assert_eq!((b.x, b.y), (0.9, 0.0));
        assert!((b.w - 0.1).abs() < 1e-6 && (b.h - 0.2).abs() < 1e-6);
    }

    /// Without the frame size there is nothing to scale by.
    #[test]
    fn a_report_without_its_frame_size_is_not_relayed() {
        let detail =
            DetectionDetail::parse(r#"{"objects":[{"label":"person","x":1,"y":2,"w":3,"h":4}]}"#)
                .unwrap();
        assert!(normalise(1, &detail, None).is_none());
    }
}
