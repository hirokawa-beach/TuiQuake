use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    data::{Bulletin, INTENSITIES, Level},
    graphics::MapMode,
    map::Layer,
    sound::Cue,
};

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StationGrouping {
    Prefecture,
    #[default]
    Intensity,
}

impl StationGrouping {
    pub fn label(self) -> &'static str {
        match self {
            Self::Prefecture => "都道府県別",
            Self::Intensity => "震度別",
        }
    }
}

pub const AUTO_HISTORY_ROWS: usize = 0;
pub const DEFAULT_HISTORY_ROWS: usize = 10;
pub const MAX_HISTORY_ROWS: usize = 50;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EewSound {
    #[default]
    Off,
    WarningOnly,
    ForecastAndWarning,
    BellWarningOnly,
    BellForecastAndWarning,
}

impl EewSound {
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::WarningOnly,
        Self::ForecastAndWarning,
        Self::BellWarningOnly,
        Self::BellForecastAndWarning,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "オフ",
            Self::WarningOnly => "警報のみ（組み込み音）",
            Self::ForecastAndWarning => "予報と警報（組み込み音）",
            Self::BellWarningOnly => "警報のみ（端末ベル）",
            Self::BellForecastAndWarning => "予報と警報（端末ベル）",
        }
    }

    pub fn plays(self, cue: Cue) -> bool {
        match self {
            Self::Off => false,
            Self::WarningOnly | Self::BellWarningOnly => cue == Cue::Warning,
            Self::ForecastAndWarning | Self::BellForecastAndWarning => true,
        }
    }

    pub fn supported(self, embedded: bool) -> bool {
        embedded || self == Self::Off || self.uses_bell()
    }

    pub fn uses_bell(self) -> bool {
        matches!(self, Self::BellWarningOnly | Self::BellForecastAndWarning)
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ForecastMinimum {
    #[default]
    #[serde(alias = "any")]
    One,
    Two,
    Three,
    #[serde(
        alias = "five_lower",
        alias = "five_upper",
        alias = "six_lower",
        alias = "six_upper",
        alias = "seven"
    )]
    Four,
}

impl ForecastMinimum {
    pub const ALL: [Self; 4] = [Self::One, Self::Two, Self::Three, Self::Four];

    pub fn label(self) -> &'static str {
        match self {
            Self::One => "震度1以上",
            Self::Two => "震度2以上",
            Self::Three => "震度3以上",
            Self::Four => "震度4以上",
        }
    }

    pub fn choice_label(self) -> &'static str {
        INTENSITIES[self as usize]
    }

    pub fn matches(self, forecast: &Bulletin) -> bool {
        forecast
            .maximum
            .as_ref()
            .and_then(Level::forecast_badge)
            .and_then(|level| level.index())
            .is_some_and(|index| index >= self as u8)
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct Settings {
    pub map: MapMode,
    pub national: bool,
    pub layer: Layer,
    pub station_grouping: StationGrouping,
    pub history_rows: usize,
    // None also identifies settings from releases that only had a terminal bell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eew_sound: Option<EewSound>,
    pub eew_forecast_minimum: ForecastMinimum,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            map: MapMode::default(),
            national: false,
            layer: Layer::default(),
            station_grouping: StationGrouping::default(),
            history_rows: DEFAULT_HISTORY_ROWS,
            eew_sound: None,
            eew_forecast_minimum: ForecastMinimum::default(),
        }
    }
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        let directory = if cfg!(windows) {
            env::var_os("APPDATA")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        } else {
            env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .or_else(|| env::home_dir().map(|home| home.join(".config")))
        }?;
        let app_directory = if cfg!(windows) {
            "TuiQuake"
        } else {
            "tuiquake"
        };
        Some(directory.join(app_directory).join("settings.json"))
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(bytes) => {
                let mut settings: Self =
                    serde_json::from_slice(&bytes).map_err(io::Error::other)?;
                settings.history_rows = settings.history_rows.min(MAX_HISTORY_ROWS);
                Ok(settings)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(self, path: &Path) -> io::Result<()> {
        let data = serde_json::to_vec_pretty(&self).map_err(io::Error::other)?;
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)?;
        }
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        // Keep the previous file intact if writing the new settings fails.
        let result = fs::write(&temporary, data).and_then(|()| fs::rename(&temporary, path));
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_from_earlier_builds_load_within_the_new_range() {
        for (old, expected) in [
            ("any", ForecastMinimum::One),
            ("five_lower", ForecastMinimum::Four),
            ("five_upper", ForecastMinimum::Four),
            ("six_lower", ForecastMinimum::Four),
            ("six_upper", ForecastMinimum::Four),
            ("seven", ForecastMinimum::Four),
        ] {
            let settings: Settings = serde_json::from_value(serde_json::json!({
                "eew_sound": "forecast_and_warning",
                "eew_forecast_minimum": old,
                "history_rows": 20
            }))
            .unwrap();
            assert_eq!(settings.eew_forecast_minimum, expected);
            assert_eq!(settings.eew_sound, Some(EewSound::ForecastAndWarning));
            assert_eq!(settings.history_rows, 20);
        }
    }

    #[test]
    fn old_bell_settings_need_a_choice_and_explicit_off_is_remembered() {
        for old in [
            r#"{"map":"sixel","history_rows":20}"#,
            r#"{"map":"sixel","history_rows":20,"eew_bell":false}"#,
            r#"{"map":"sixel","history_rows":20,"eew_bell":true}"#,
        ] {
            let mut settings: Settings = serde_json::from_str(old).unwrap();
            assert_eq!(settings.eew_sound, None);
            assert!(settings.map == MapMode::Sixel);
            assert_eq!(settings.history_rows, 20);
            for mode in EewSound::ALL {
                settings.eew_sound = Some(mode);
                let saved = serde_json::to_vec(&settings).unwrap();
                let loaded: Settings = serde_json::from_slice(&saved).unwrap();
                assert_eq!(loaded.eew_sound, Some(mode));
                assert!(loaded.map == MapMode::Sixel);
                assert_eq!(loaded.history_rows, 20);
            }
        }
    }

    #[test]
    fn notification_modes_filter_forecasts_and_warnings() {
        assert!(!EewSound::Off.plays(Cue::Forecast));
        assert!(!EewSound::Off.plays(Cue::Warning));
        assert!(!EewSound::WarningOnly.plays(Cue::Forecast));
        assert!(EewSound::WarningOnly.plays(Cue::Warning));
        assert!(EewSound::ForecastAndWarning.plays(Cue::Forecast));
        assert!(EewSound::ForecastAndWarning.plays(Cue::Warning));
        assert!(!EewSound::BellWarningOnly.plays(Cue::Forecast));
        assert!(EewSound::BellWarningOnly.plays(Cue::Warning));
        assert!(EewSound::BellForecastAndWarning.plays(Cue::Forecast));
        assert!(EewSound::BellForecastAndWarning.plays(Cue::Warning));
    }

    #[test]
    fn missing_layer_uses_stations_and_saved_regions_are_preserved() {
        let defaults: Settings = serde_json::from_str("{}").unwrap();
        let saved: Settings = serde_json::from_str(r#"{"layer":"regions"}"#).unwrap();
        assert_eq!(defaults.layer, Layer::Stations);
        assert_eq!(saved.layer, Layer::Regions);
    }
}
