//! What a Device says about its firmware in the body of an OTA request.
use serde_json::Value;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct FirmwareReport {
    pub version: Option<String>,
    /// ESP32: the ELF SHA-256 in the image. Panel: the build id of its package.
    pub build_id: Option<String>,
    pub board_type: Option<String>,
    pub board_name: Option<String>,
    /// Whether the Device can replace its firmware over the network.
    pub updatable: bool,
    /// The smallest app slot; an image must fit it.
    pub slot_size: Option<i64>,
    /// How often the Device asks again. `None`: only when it starts.
    pub poll_seconds: Option<i64>,
    /// The build the Device is fetching, or holds until it is idle.
    pub updating: Option<String>,
    /// The running build is new and the Device may still go back to the previous one.
    pub trial: bool,
}

impl FirmwareReport {
    /// `None` when the body names no version: a client that is not a firmware.
    pub(crate) fn parse(body: &Value) -> Option<Self> {
        let application = &body["application"];
        let board = &body["board"];
        let version = text(&application["version"])?;
        let build_id = text(&application["elf_sha256"]).or_else(|| text(&application["build_id"]));
        let (updatable, slot_size) = match body["partition_table"].as_array() {
            Some(partitions) => {
                // Type 0 is an app, subtypes 0x10..0x1f are the OTA slots.
                let slots: Vec<i64> = partitions
                    .iter()
                    .filter(|p| {
                        p["type"].as_i64() == Some(0)
                            && matches!(p["subtype"].as_i64(), Some(0x10..=0x1f))
                    })
                    .filter_map(|p| p["size"].as_i64())
                    .collect();
                (slots.len() >= 2, slots.into_iter().min())
            }
            None => (text(&application["build_id"]).is_some(), None),
        };
        Some(Self {
            version: Some(version),
            build_id,
            board_type: text(&board["type"]),
            board_name: text(&board["name"]),
            updatable,
            slot_size,
            poll_seconds: body["update"]["poll_seconds"]
                .as_i64()
                .filter(|seconds| *seconds > 0),
            updating: text(&body["update"]["build_id"]),
            trial: body["update"]["trial"] == true,
        })
    }
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|value| !value.is_empty() && value.len() <= 256)
        .map(str::to_owned)
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
