//! One file for each area of the Studio. A new one is registered here, in one line.

pub(crate) mod cars;
mod champ;
mod data;
mod liveries;
mod media;
mod menus;
mod paint;
mod pictures;
mod project;
mod scripts;
mod publish;
mod sounds;
mod test;
mod tracks;

use crate::Area;

pub fn all() -> Vec<Area> {
    vec![
        Area::new("project", project::run).reads(&[
            "new_project", "open_project", "close_project", "project_info", "project_revision", "recent_projects",
            "forget_project", "read_file", "history", "check", "build", "read_settings", "set_setting", "doctor",
        ]),
        Area::new("cars", cars::run)
            .reads(&["game_cars", "render_car", "open_in_blender", "blender_state"])
            .builds(cars::build),
        Area::new("paint", paint::run).reads(&["paint_preview", "show_paint"]).checks(paint::check),
        Area::new("liveries", liveries::run)
            .reads(&["list_paintable_cars", "render_livery", "show_livery"])
            .builds(liveries::build),
        Area::new("tracks", tracks::run)
            .reads(&["track_checks", "track_view"])
            .checks(tracks::check)
            .builds(tracks::build),
        Area::new("menus", menus::run).reads(&["read_pages"]).checks(menus::check).builds(menus::build),
        Area::new("pictures", pictures::run).reads(&[
            "picture_list", "picture_thumb", "picture_thumbs", "game_pictures", "game_picture_image", "game_picture_previews",
        ]),
        Area::new("sounds", sounds::run).reads(&["sound_list", "sound_game_list", "sound_wave"]),
        Area::new("data", data::run)
            .reads(&["list_cars", "data_changes", "car_picture"])
            .checks(data::check).builds(data::build),
        Area::new("championships", champ::run)
            .reads(&["championship_list", "championship_cars", "championship_courses", "championship_course_picture"])
            .builds(champ::build),
        Area::new("test", test::run).reads(&[
            "find_game", "start_game", "stop_game", "game_state", "reload_game", "screenshot", "picture_at", "find_picture",
            "find_picture_stop", "game_command",
        ]),
        Area::new("scripts", scripts::run).reads(&[
            "lang_errors", "lang_complete", "lang_hover", "lang_signature", "lang_definition", "lang_reload",
            "lang_peek_declaration", "event_list", "debug_break", "debug_start", "debug_run", "debug_pause", "debug_step",
            "debug_fire", "debug_stop", "debug_state", "debug_values", "version_list", "version_save", "version_diff",
            "version_blame", "version_file",
        ]),
        Area::new("publish", publish::run)
            .reads(&[
                "publish_info", "publish_check", "publish", "update_page", "publish_progress", "publish_cancel", "publish_state",
                "workshop_sign_in", "workshop_sign_out",
            ])
            .checks(publish::check),
    ]
}
