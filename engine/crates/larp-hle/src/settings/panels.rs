//! Host-only F10 settings. Share the existing PanelScale target's live,
//! out-of-block routing. The key selects the individual panel property.

use super::{Setting, Target, When, layer_default};
use larp_game::settings::{Choice, Page};
use larp_gpu::overlay::{self, PanelPosition};

macro_rules! percentages {
    ($($n:literal),+) => {
        &[$(Choice { text: concat!(stringify!($n), "%"), value: $n as f64 / 100.0 }),+]
    };
}

const TOGGLE: &[Choice] = &[Choice { text: "off", value: 0.0 }, Choice { text: "on", value: 1.0 }];

pub(super) const EXTRA: &[Setting] = &[
    Setting {
        key: "panel_position",
        page: Page::Picture,
        label: "Performance overlay position",
        about: "Choose which corner of the screen shows F9.",
        target: Target::PanelScale,
        choices: &[
            Choice { text: "top-left", value: PanelPosition::TopLeft as u32 as f64 },
            Choice { text: "top-right", value: PanelPosition::TopRight as u32 as f64 },
            Choice { text: "bottom-left", value: PanelPosition::BottomLeft as u32 as f64 },
            Choice { text: "bottom-right", value: PanelPosition::BottomRight as u32 as f64 },
        ],
        when: When::Now,
        env: Some("LARP_PANEL_POSITION"),
    },
    Setting {
        key: "panel_primary",
        page: Page::Picture,
        label: "F9 main FPS",
        about: "Choose the headline rate. Output includes generated frames. Native counts the game’s own frames.",
        target: Target::PanelScale,
        choices: &[
            Choice { text: "output", value: 0.0 },
            Choice { text: "native", value: 1.0 },
        ],
        when: When::Now,
        env: Some("LARP_PANEL_PRIMARY"),
    },
    Setting {
        key: "panel_window",
        page: Page::Picture,
        label: "FPS averaging window",
        about: "Choose how long F9 and F10 average the game’s native frames. Session includes all play time since startup.",
        target: Target::PanelScale,
        choices: &[
            Choice { text: "session", value: 0.0 },
            Choice { text: "10s", value: 10.0 },
            Choice { text: "30s", value: 30.0 },
            Choice { text: "60s", value: 60.0 },
        ],
        when: When::Now,
        env: Some("LARP_PANEL_WINDOW"),
    },
    Setting {
        key: "panel_average",
        page: Page::Picture,
        label: "Average FPS (native)",
        about: "Show the native average on F9. F10 always shows this value, even with F9 closed.",
        target: Target::PanelScale,
        choices: TOGGLE,
        when: When::Now,
        env: Some("LARP_PANEL_AVERAGE"),
    },
    Setting {
        key: "panel_graph",
        page: Page::Picture,
        label: "Frame time graph",
        about: "Show recent native frame times and spikes. Switch this off for a shorter F9 panel.",
        target: Target::PanelScale,
        choices: TOGGLE,
        when: When::Now,
        env: Some("LARP_PANEL_GRAPH"),
    },
    Setting {
        key: "panel_lows",
        page: Page::Picture,
        label: "Frame lows",
        about: "Show the 1% low. Expanded F9 also shows the 0.1% low and the slowest frame.",
        target: Target::PanelScale,
        choices: TOGGLE,
        when: When::Now,
        env: Some("LARP_PANEL_LOWS"),
    },
    Setting {
        key: "panel_resolution",
        page: Page::Picture,
        label: "Render resolution",
        about: "Show the game’s internal and output resolutions when available.",
        target: Target::PanelScale,
        choices: TOGGLE,
        when: When::Now,
        env: Some("LARP_PANEL_RESOLUTION"),
    },
    Setting {
        key: "panel_pipelines",
        page: Page::Picture,
        label: "Pipeline details",
        about: "Show shader pipeline counters at the bottom of expanded F9.",
        target: Target::PanelScale,
        choices: TOGGLE,
        when: When::Now,
        env: Some("LARP_PANEL_PIPELINES"),
    },
    Setting {
        key: "menu_scale",
        page: Page::Picture,
        label: "Settings menu size",
        about: "Resize the F10 menu and its text. The menu stays centered.",
        target: Target::PanelScale,
        choices: percentages!(75, 80, 85, 90, 95, 100, 105, 110, 115),
        when: When::Now,
        env: Some("LARP_MENU_SCALE"),
    },
    Setting {
        key: "overlay_opacity",
        page: Page::Picture,
        label: "Overlay opacity",
        about: "Lower values show more of the game behind F9, F10 and notices. Text stays solid.",
        target: Target::PanelScale,
        choices: percentages!(40, 45, 50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 100),
        when: When::Now,
        env: Some("LARP_OVERLAY_OPACITY"),
    },
];

pub(super) fn apply(def: &Setting, value: Option<f64>) {
    let value = value.unwrap_or_else(|| {
        def.choices.iter().find(|c| Some(c.text) == layer_default(def)).unwrap().value
    });
    let percent = (value * 100.0).round() as u32;
    match def.key {
        "panel_position" => overlay::ask_panel_position(PanelPosition::from_index(value as u32)),
        "overlay_opacity" => overlay::ask_overlay_opacity(percent),
        "menu_scale" => overlay::ask_menu_scale(percent),
        "panel_scale" => overlay::ask_panel_scale(percent),
        _ => overlay::perf::set_panel_detail(def.key, value as u32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{parse, parse_panel_scale_env};

    #[test]
    fn percentage_ranges_and_all_file_choices_are_unambiguous() {
        for def in EXTRA {
            assert_eq!(parse(def, "default"), Some(None));
            assert_eq!(parse(def, "unknown"), None);
            assert!(def.choices.iter().any(|c| Some(c.text) == layer_default(def)));
            for (i, choice) in def.choices.iter().enumerate() {
                assert_eq!(parse(def, choice.text), Some(Some(i)));
            }
            if def.key.starts_with("panel_") {
                assert_eq!(parse(def, "middle"), None);
                continue;
            }
            let (lo, hi) = if def.key == "menu_scale" { (75, 115) } else { (40, 100) };
            for n in lo..=hi {
                let factor = f64::from(n) / 100.0;
                for text in [format!("{n}"), format!("{n}%"), factor.to_string()] {
                    assert_eq!(parse_panel_scale_env(&text, lo, hi), Some(factor));
                }
                assert_eq!(parse(def, &format!("{n}%")).is_some(), n % 5 == 0);
            }
            for text in [format!("{}%", lo - 1), format!("{}", hi + 1), "NaN".into(), "inf".into()] {
                assert_eq!(parse_panel_scale_env(&text, lo, hi), None);
            }
        }
    }
}
