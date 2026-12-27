//! Search results as a list in a panel, for the window (alpha 7, lane
//! RP3a): the results of two searches are two lists, so the panel is
//! drawn anew when one takes the other's place. No window, no runtime and
//! no disk: only what the window's model reads from the app.

#![allow(clippy::unwrap_used)]

use diroxide_app::commands::ids;
use diroxide_app::{App, AppEvent, AppOptions};
use diroxide_core::{Command, CommandId, Place, Side};
use diroxide_gui::model;

fn made_up(name: &str) -> Place {
    Place::parse(&format!("sftp://made-up.example/{name}")).unwrap()
}

fn run(app: &mut App, id: CommandId) {
    app.handle(AppEvent::Command(Command::new(id)));
}

#[test]
fn the_next_searchs_results_in_the_same_panel_are_another_list() {
    let mut app = App::new(AppOptions::new(made_up("work"), made_up("there")));
    let folder = model::generation(&app, Side::Left);
    let mut seen = vec![folder];
    for _ in 0..2 {
        run(&mut app, ids::NEWEST_FILES);
        assert_eq!(model::generation(&app, Side::Left), folder, "closed");
        run(&mut app, ids::SEARCH_RESULTS_HERE);
        assert!(app.panel(Side::Left).shows_list());
        let now = model::generation(&app, Side::Left);
        assert!(!seen.contains(&now), "drawn anew");
        assert_eq!(model::generation(&app, Side::Left), now, "and once");
        seen.push(now);
        // The next search starts from the folder, so the list is left.
        run(&mut app, ids::UP);
    }
}
