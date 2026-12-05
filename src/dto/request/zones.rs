use garde::Validate;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::dto::serde_helpers::double_option;

/// Largest value a `decimal(10,2) unsigned` zone column holds.
const DECIMAL_10_2_MAX: f64 = 99_999_999.99;

#[derive(Debug, Default, Serialize, Deserialize, ToSchema, Validate)]
pub struct CreateZoneRequest {
    #[garde(length(min = 1, max = 64))]
    pub name: String,
    /// `Active`, `Inclusive`, `Exclusive`, `Preclusive`, `Inactive` or `Privacy`.
    #[garde(length(max = 32))]
    pub r#type: String,
    /// `Pixels` or `Percent`.
    #[garde(length(max = 32))]
    pub units: String,
    /// Polygon, `"x1,y1 x2,y2 ..."`. `Zones.Coords` is TINYTEXT (255 bytes).
    #[garde(length(max = 255))]
    pub coords: String,
    /// Ignored: the count is taken from `coords`. Kept so existing clients
    /// that send it still validate.
    #[garde(skip)]
    #[serde(default)]
    pub num_coords: u8,
    /// `AlarmedPixels` (default), `FilteredPixels` or `Blobs`.
    #[garde(inner(length(max = 32)))]
    #[serde(default)]
    pub check_method: Option<String>,
    #[garde(skip)]
    #[serde(default)]
    pub alarm_rgb: Option<u32>,
    /// Pixel difference, 0-255.
    #[garde(inner(range(max = 255)))]
    #[serde(default)]
    pub min_pixel_threshold: Option<u16>,
    #[garde(inner(range(max = 255)))]
    #[serde(default)]
    pub max_pixel_threshold: Option<u16>,
    #[garde(inner(range(min = 0.0, max = DECIMAL_10_2_MAX)))]
    #[serde(default)]
    pub min_alarm_pixels: Option<f64>,
    #[garde(inner(range(min = 0.0, max = DECIMAL_10_2_MAX)))]
    #[serde(default)]
    pub max_alarm_pixels: Option<f64>,
    #[garde(skip)]
    #[serde(default)]
    pub filter_x: Option<u8>,
    #[garde(skip)]
    #[serde(default)]
    pub filter_y: Option<u8>,
    #[garde(inner(range(min = 0.0, max = DECIMAL_10_2_MAX)))]
    #[serde(default)]
    pub min_filter_pixels: Option<f64>,
    #[garde(inner(range(min = 0.0, max = DECIMAL_10_2_MAX)))]
    #[serde(default)]
    pub max_filter_pixels: Option<f64>,
    #[garde(inner(range(min = 0.0, max = DECIMAL_10_2_MAX)))]
    #[serde(default)]
    pub min_blob_pixels: Option<f64>,
    #[garde(inner(range(min = 0.0, max = DECIMAL_10_2_MAX)))]
    #[serde(default)]
    pub max_blob_pixels: Option<f64>,
    #[garde(skip)]
    #[serde(default)]
    pub min_blobs: Option<u16>,
    #[garde(skip)]
    #[serde(default)]
    pub max_blobs: Option<u16>,
    #[garde(skip)]
    #[serde(default)]
    pub overload_frames: Option<u16>,
    #[garde(skip)]
    #[serde(default)]
    pub extend_alarm_frames: Option<u16>,
    /// The box drawn round the smallest object that should alarm, as
    /// `x1,y1 x2,y2` in percent of the frame (like `coords`).
    #[garde(custom(valid_object_coords))]
    #[serde(default)]
    pub object_coords: Option<String>,
}

/// Partial update: a field left out is unchanged; `null` clears a nullable one.
#[derive(Debug, Default, Serialize, Deserialize, ToSchema, Validate)]
pub struct UpdateZoneRequest {
    #[garde(inner(length(min = 1, max = 64)))]
    #[serde(default)]
    pub name: Option<String>,
    #[garde(inner(length(max = 32)))]
    #[serde(default)]
    pub r#type: Option<String>,
    #[garde(inner(length(max = 32)))]
    #[serde(default)]
    pub units: Option<String>,
    /// New polygon; `num_coords` and `area` are recomputed from it.
    #[garde(inner(length(max = 255)))]
    #[serde(default)]
    pub coords: Option<String>,
    /// Earlier name for `coords`, still accepted.
    #[garde(inner(length(max = 255)))]
    #[serde(default)]
    pub polygon: Option<String>,
    #[garde(inner(length(max = 32)))]
    #[serde(default)]
    pub check_method: Option<String>,
    #[garde(skip)]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<u32>)]
    pub alarm_rgb: Option<Option<u32>>,
    #[garde(inner(inner(range(max = 255))))]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<u16>)]
    pub min_pixel_threshold: Option<Option<u16>>,
    #[garde(inner(inner(range(max = 255))))]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<u16>)]
    pub max_pixel_threshold: Option<Option<u16>>,
    #[garde(inner(inner(range(min = 0.0, max = DECIMAL_10_2_MAX))))]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<f64>)]
    pub min_alarm_pixels: Option<Option<f64>>,
    #[garde(inner(inner(range(min = 0.0, max = DECIMAL_10_2_MAX))))]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<f64>)]
    pub max_alarm_pixels: Option<Option<f64>>,
    #[garde(skip)]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<u8>)]
    pub filter_x: Option<Option<u8>>,
    #[garde(skip)]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<u8>)]
    pub filter_y: Option<Option<u8>>,
    #[garde(inner(inner(range(min = 0.0, max = DECIMAL_10_2_MAX))))]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<f64>)]
    pub min_filter_pixels: Option<Option<f64>>,
    #[garde(inner(inner(range(min = 0.0, max = DECIMAL_10_2_MAX))))]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<f64>)]
    pub max_filter_pixels: Option<Option<f64>>,
    #[garde(inner(inner(range(min = 0.0, max = DECIMAL_10_2_MAX))))]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<f64>)]
    pub min_blob_pixels: Option<Option<f64>>,
    #[garde(inner(inner(range(min = 0.0, max = DECIMAL_10_2_MAX))))]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<f64>)]
    pub max_blob_pixels: Option<Option<f64>>,
    #[garde(skip)]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<u16>)]
    pub min_blobs: Option<Option<u16>>,
    #[garde(skip)]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<u16>)]
    pub max_blobs: Option<Option<u16>>,
    #[garde(skip)]
    #[serde(default)]
    pub overload_frames: Option<u16>,
    #[garde(skip)]
    #[serde(default)]
    pub extend_alarm_frames: Option<u16>,
    /// See [`CreateZoneRequest::object_coords`]; `null` clears it.
    #[garde(custom(valid_object_coords_update))]
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<String>)]
    pub object_coords: Option<Option<String>>,
}

/// `x1,y1 x2,y2`, each number up to three digits with up to two decimals: the
/// form ZoneMinder's zone editor saves and checks (`web/includes/actions/zone.php`).
/// ZoneMinder blanks anything else silently; the API says why instead.
fn object_coords_ok(v: &str) -> bool {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"^\d{1,3}(\.\d{1,2})?,\d{1,3}(\.\d{1,2})? \d{1,3}(\.\d{1,2})?,\d{1,3}(\.\d{1,2})?$",
        )
        .expect("object_coords pattern")
    });
    RE.is_match(v)
}

fn valid_object_coords(v: &Option<String>, _: &()) -> garde::Result {
    match v.as_deref() {
        None => Ok(()),
        Some(s) if object_coords_ok(s) => Ok(()),
        Some(_) => Err(garde::Error::new(
            "must be `x1,y1 x2,y2` in percent of the frame",
        )),
    }
}

fn valid_object_coords_update(v: &Option<Option<String>>, ctx: &()) -> garde::Result {
    match v {
        Some(inner) => valid_object_coords(inner, ctx),
        None => Ok(()),
    }
}

#[cfg(test)]
mod object_coords_tests {
    use super::object_coords_ok;

    #[test]
    fn accepts_what_the_zone_editor_saves() {
        assert!(object_coords_ok("10,20 30.5,40.25"));
        assert!(object_coords_ok("0,0 100,100"));
    }

    #[test]
    fn rejects_anything_else() {
        for bad in [
            "",
            "10,20",
            "10,20 30,40 50,60",
            "10.123,20 30,40",
            "a,b c,d",
            "10,20  30,40",
            "-1,0 2,3",
        ] {
            assert!(!object_coords_ok(bad), "{bad:?}");
        }
    }
}
