use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// A signed playlist link for a player that can only authenticate in the URL.
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct MediaLinkResponse {
    /// The playlist path with its signature, ready for a player: prefix it
    /// with the server's origin. The playlist signs every URI it lists.
    #[schema(example = "/api/v3/live/1/hls/master.m3u8?st=1.m.1.3.1760000000.1762592000.Q2…")]
    pub playlist_url: String,
    /// The signature alone (`st`), for building other URLs of the same
    /// monitor or event.
    pub token: String,
    /// Unix time the link stops working.
    pub expires_at: i64,
}

/// Signed RTSP links to a monitor's live video, for players that take one
/// URL (Home Assistant, VLC, NVRs).
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct RtspLinkResponse {
    /// Plain RTSP. Video only, RTP over the RTSP connection (TCP).
    #[schema(example = "rtsp://zm.lan:8554/live/1?st=1.m.1.3.1760000000.1762592000.Q2…")]
    pub url: String,
    /// RTSP over TLS, when the server has an RTSPS port.
    pub tls_url: Option<String>,
    /// The stream the link plays now. A link made with `?stream=secondary`
    /// plays `primary` while the monitor has no sub stream, and moves to
    /// the sub stream once the monitor has one.
    pub stream: crate::streaming::source::SourceStream,
    /// The signature alone (`st`).
    pub token: String,
    /// Unix time the link stops working.
    pub expires_at: i64,
}

/// A short-lived, read-only token for media URLs.
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct MediaTokenResponse {
    /// Add it to a media URL as `st=<token>`.
    #[schema(example = "1.u.3.1760000000.1760000900.Q2…")]
    pub token: String,
    /// Unix time the token stops working. Mint another before then.
    pub expires_at: i64,
}
