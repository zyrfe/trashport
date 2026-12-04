//! Local sound preferences in the main and pause menus.
use crate::style::*;
use bevy::{prelude::*, ui_widgets::Activate};
use sound::SoundSettings;

#[derive(Component, Clone, Copy)]
pub(crate) enum AudioButton {
    Mute,
    Master(f32),
    Effects(f32),
    Ambience(f32),
}
#[derive(Component)]
pub(crate) struct AudioLabel;

pub(crate) fn controls(p: &mut ChildSpawnerCommands) {
    p.spawn((text_colored("Sound", 13.5, 600, MUTED), AudioLabel));
    p.spawn((
        Node {
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(5),
            row_gap: px(5),
            ..default()
        },
        children![
            button("Mute / unmute", 13.0, AudioButton::Mute),
            button("Volume −", 13.0, AudioButton::Master(-0.1)),
            button("Volume +", 13.0, AudioButton::Master(0.1)),
            button("Effects −", 13.0, AudioButton::Effects(-0.1)),
            button("Effects +", 13.0, AudioButton::Effects(0.1)),
            button("Ambience −", 13.0, AudioButton::Ambience(-0.1)),
            button("Ambience +", 13.0, AudioButton::Ambience(0.1)),
        ],
    ));
}

pub(crate) fn activate(
    event: On<Activate>,
    buttons: Query<&AudioButton>,
    settings: Option<ResMut<SoundSettings>>,
) {
    let (Ok(button), Some(mut settings)) = (buttons.get(event.entity), settings) else {
        return;
    };
    match *button {
        AudioButton::Mute => settings.muted = !settings.muted,
        AudioButton::Master(delta) => settings.master = (settings.master + delta).clamp(0.0, 1.0),
        AudioButton::Effects(delta) => {
            settings.effects = (settings.effects + delta).clamp(0.0, 1.0)
        }
        AudioButton::Ambience(delta) => {
            settings.ambience = (settings.ambience + delta).clamp(0.0, 1.0)
        }
    }
}

pub(crate) fn labels(
    settings: Option<Res<SoundSettings>>,
    mut labels: Query<&mut Text, With<AudioLabel>>,
) {
    let Some(settings) = settings else {
        return;
    };
    for mut text in &mut labels {
        let value = format!(
            "Sound{} · Volume {:.0}% · Effects {:.0}% · Ambience {:.0}%",
            if settings.muted { " (muted)" } else { "" },
            settings.master * 100.0,
            settings.effects * 100.0,
            settings.ambience * 100.0
        );
        if text.0 != value {
            text.0 = value;
        }
    }
}
