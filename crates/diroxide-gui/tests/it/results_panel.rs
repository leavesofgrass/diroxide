//! Search results as a list in a panel, for the window (alpha 7, lanes
//! RP3a and RP5): the results of two searches are two lists, so the panel
//! is drawn anew when one takes the other's place. That test has no
//! window, no runtime and no disk: only what the window's model reads
//! from the app. The module `window` reads the list box and its options
//! as a screen reader finds them; its searches walk a folder the test
//! made, and no command there copies, moves or deletes a file.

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

#[cfg(feature = "gui")]
mod window {
    use std::path::{Path, PathBuf};

    use diroxide_app::commands::ids;
    use diroxide_app::config::TreeRoles;
    use diroxide_app::keymap::Platform;
    use diroxide_app::{AppEvent, Request, test_doors};
    use diroxide_core::{Key, Place, Side};
    use diroxide_gui::model;
    use masonry::accesskit::Role;
    use masonry::core::PointerButton;

    use crate::rig::{HostOf, Rig, SIZE, app_on, app_with, fixture, name_of};

    const TEXTS: [&str; 4] = ["a.txt", "b.txt", "c.txt", "notes.txt"];

    /// A folder `work` with four texts, a table and a folder, and an
    /// empty folder `there` for the other panel.
    fn folders() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = fixture(&[], &["work/Photos", "there"]);
        let work = dir.path().join("work");
        for name in TEXTS.iter().chain(&["budget.xlsx"]) {
            std::fs::write(work.join(name), b"words").unwrap();
        }
        let there = dir.path().join("there");
        (dir, work, there)
    }

    fn window(work: &Path, there: &Path) -> Rig {
        let (app, runtime) = app_on(work, there);
        Rig::new(app, runtime)
    }

    /// A search from the active panel, its results in that panel.
    fn results_here(rig: &mut Rig, expression: &str) {
        rig.press("ctrl+f");
        rig.type_text(expression);
        rig.press("enter");
        rig.run(ids::SEARCH_RESULTS_HERE.as_str());
        assert!(rig.dialog_name().is_none(), "in the panel, not a dialog");
        assert!(rig.f.app().panel(Side::Left).shows_list());
    }

    /// A search whose walk the test plays, nothing read, its results in
    /// the left panel before any row came. Its number.
    fn running(rig: &mut Rig) -> u64 {
        rig.press("ctrl+f");
        rig.type_text("*.txt");
        let enter = Key::parse("enter").unwrap();
        let _ = rig.f.app_mut().handle(AppEvent::Key(enter));
        let asked = rig.f.app_mut().take_requests();
        let search = asked.into_iter().find_map(|r| match r {
            Request::Search { search, .. } => Some(search),
            _ => None,
        });
        rig.run(ids::SEARCH_RESULTS_HERE.as_str());
        assert!(rig.f.app().panel(Side::Left).shows_list());
        search.unwrap()
    }

    /// The walk found these files of the folder.
    fn found(rig: &mut Rig, search: u64, work: &Path, names: &[&str]) {
        let places: Vec<Place> = names
            .iter()
            .map(|name| Place::parse(work.join(name).to_str().unwrap()).unwrap())
            .collect();
        let event = test_doors::search_found(search, places);
        let now = rig.now;
        rig.f.event(&mut HostOf(&mut rig.h), event, now);
        rig.settle();
    }

    /// The left list box as a screen reader finds it.
    struct ListBox {
        name: String,
        description: String,
        size: usize,
        several: bool,
        /// Each option's name, place in the set, and whether it is
        /// selected.
        options: Vec<(String, Option<usize>, bool)>,
        /// The label an empty list has in place of options.
        empty: Option<String>,
    }

    impl ListBox {
        /// The files' names, in order.
        fn names(&self) -> Vec<&str> {
            let options = self.options.iter();
            options.map(|o| o.0.split(", ").next().unwrap()).collect()
        }
    }

    fn list_box(rig: &Rig) -> ListBox {
        let list = rig.h.access_node(rig.panel_id(Side::Left)).unwrap();
        assert_eq!(list.role(), Role::ListBox);
        let mut empty = None;
        let mut options = Vec::new();
        for node in list.children() {
            if node.role() == Role::Label {
                empty = Some(name_of(&node));
                continue;
            }
            assert_eq!(node.role(), Role::ListBoxOption);
            // A mark is the selected state on Windows and Linux; on macOS
            // it is the word in the name, with no state
            // (`model::states_in_name`).
            let name = name_of(&node);
            let selected = if model::states_in_name() {
                assert_eq!(node.is_selected(), None, "no state on macOS: {name}");
                name.contains(", selected")
            } else {
                node.is_selected().unwrap_or(false)
            };
            options.push((name, node.position_in_set(), selected));
        }
        ListBox {
            name: name_of(&list),
            description: list.data().description().unwrap_or_default().to_owned(),
            size: list.size_of_set().unwrap_or(0),
            several: list.is_multiselectable(),
            options,
            empty,
        }
    }

    /// The names of every list box in the window.
    fn list_boxes(rig: &Rig) -> Vec<String> {
        let nodes = rig.walk().into_iter();
        let lists = nodes.filter(|(role, _)| *role == Role::ListBox);
        lists.map(|(_, name)| name).collect()
    }

    /// The name of the row the app's cursor is on, in the shown list.
    fn cursor(rig: &Rig) -> String {
        let list = rig.f.app().panel(Side::Left).shown_list();
        list.focused().unwrap().label.clone()
    }

    /// The focused option, which is the app's cursor row; its whole name.
    fn focused(rig: &Rig) -> String {
        let (role, name) = rig.focus_node();
        assert_eq!(role, Role::ListBoxOption, "{name}");
        assert!(name.starts_with(&cursor(rig)), "{name}, {}", cursor(rig));
        name
    }

    /// The place under the hidden folder's own cursor.
    fn beneath(rig: &Rig) -> Option<Place> {
        rig.f.app().panel(Side::Left).focused_place()
    }

    fn title(rig: &Rig) -> String {
        diroxide_gui::window_title(rig.f.app(), "diroxide")
    }

    #[test]
    fn the_results_are_the_panels_list_box_with_name_size_and_options() {
        let (_dir, work, there) = folders();
        let mut rig = window(&work, &there);
        results_here(&mut rig, "*.txt");
        let list = list_box(&rig);
        assert_eq!(list.name, "Left panel, Results");
        // No columns, so no description that would name them.
        assert_eq!(list.description, "");
        assert_eq!((list.size, &list.empty), (4, &None));
        assert!(list.several);
        let mut names = list.names();
        names.sort_unstable();
        assert_eq!(names, TEXTS);
        for (at, (name, place, selected)) in list.options.iter().enumerate() {
            assert!(name.contains(".txt, in work, "), "{name}");
            assert_eq!(*place, Some(at));
            assert!(!selected);
        }
        assert_eq!(title(&rig), "Results - diroxide");
        let header = model::panel_header(rig.f.app(), Side::Left);
        assert!(header.starts_with("Results, left panel"), "{header}");
        let landing = "Results, 4 found, left panel, name matches *.txt";
        assert!(rig.spoken().iter().any(|l| l == landing));
        // Down moves the focus with the app's cursor; Space marks its row.
        rig.press("home");
        focused(&rig);
        rig.press("down");
        assert_eq!(focused(&rig), list.options[1].0);
        rig.press("space");
        let marked: Vec<bool> = list_box(&rig).options.iter().map(|o| o.2).collect();
        assert_eq!(marked, [false, true, false, false]);
        // From the other panel the header counts items.
        rig.press("tab");
        assert_eq!(
            model::inactive_title(rig.f.app(), Side::Left),
            "Results, left panel, 4 items"
        );
        rig.press("tab");
        // Backspace leaves it: the folder's own list again.
        rig.press("backspace");
        assert_eq!(list_box(&rig).name, "Left panel, work");
    }

    #[test]
    fn rows_that_arrive_change_the_size_and_not_the_focus_or_the_title() {
        let (_dir, work, there) = folders();
        let mut rig = window(&work, &there);
        let search = running(&mut rig);
        let list = list_box(&rig);
        assert_eq!((list.name.as_str(), list.size), ("Left panel, Results", 0));
        assert!(list.options.is_empty());
        assert_eq!(list.empty.unwrap(), "Searching, nothing found yet");
        // Recorded (lane RP5): from the other panel a search still
        // running counts no items, and does not say it is searching.
        assert_eq!(
            model::inactive_title(rig.f.app(), Side::Left),
            "Results, left panel, no items"
        );
        assert_eq!(title(&rig), "Results - diroxide");
        found(&mut rig, search, &work, &["notes.txt", "a.txt"]);
        rig.press("down");
        assert!(focused(&rig).starts_with("a.txt"));
        let spoken = rig.spoken().len();
        found(&mut rig, search, &work, &["b.txt", "c.txt"]);
        let list = list_box(&rig);
        assert_eq!(list.size, 4);
        assert_eq!(list.names(), ["notes.txt", "a.txt", "b.txt", "c.txt"]);
        assert!(focused(&rig).starts_with("a.txt"));
        assert_eq!(rig.spoken().len(), spoken, "{:?}", rig.spoken());
        assert_eq!(title(&rig), "Results - diroxide");
    }

    #[test]
    fn a_refine_and_a_removal_leave_the_options_that_are_shown() {
        let (_dir, work, there) = folders();
        let mut rig = window(&work, &there);
        results_here(&mut rig, "*.txt");
        rig.press("ctrl+s");
        rig.type_text("notes*");
        rig.press("enter");
        let list = list_box(&rig);
        assert_eq!((list.names(), list.size), (vec!["notes.txt"], 1));
        assert!(focused(&rig).starts_with("notes.txt"));
        rig.run(ids::FILTER_CLEAR.as_str());
        let all = list_box(&rig);
        assert_eq!(all.size, 4);
        // The first two marked, the cursor on the third.
        rig.press("home");
        rig.press("space");
        rig.press("space");
        rig.run(ids::SEARCH_REMOVE_ROW.as_str());
        let left = list_box(&rig);
        assert_eq!(left.size, 2);
        assert_eq!(left.names(), all.names()[2..]);
        assert_eq!(focused(&rig), left.options[0].0);
        let said = rig.said().last().unwrap().text.clone();
        let words = "Removed 2 from the results. The files stay. ";
        let row = said.strip_prefix(words);
        let row = row.unwrap_or_else(|| panic!("{said}"));
        assert!(row.starts_with(&cursor(&rig)), "{said}");
        for name in TEXTS {
            assert!(work.join(name).exists(), "the files stay");
        }
    }

    #[test]
    fn a_search_that_found_nothing_is_an_empty_results_list() {
        let (_dir, work, there) = folders();
        let mut rig = window(&work, &there);
        results_here(&mut rig, "*.zzz");
        let list = list_box(&rig);
        assert_eq!((list.name.as_str(), list.size), ("Left panel, Results", 0));
        assert!(list.options.is_empty());
        assert_eq!(list.empty.unwrap(), "Nothing found");
    }

    /// A changed file is said by the live region once the cursor has
    /// rested on its row, and its option has the word by then, the focus
    /// still on it (lane RP6); a gone one is found by View here. Each word
    /// is right after the name.
    #[test]
    fn a_changed_and_a_gone_file_say_so_after_the_name() {
        let (dir, work, there) = folders();
        let mut rig = window(&work, &there);
        results_here(&mut rig, "*.txt");
        std::fs::write(work.join("notes.txt"), b"words, and more of them").unwrap();
        std::fs::rename(work.join("a.txt"), dir.path().join("elsewhere.txt")).unwrap();
        let go = |rig: &mut Rig, name: &str| {
            let at = list_box(rig).names().iter().position(|n| *n == name);
            rig.press("home");
            for _ in 0..at.unwrap() {
                rig.press("down");
            }
            assert!(focused(rig).starts_with(name));
        };
        go(&mut rig, "notes.txt");
        let changed = "notes.txt, changed since this list was made";
        let heard = |rig: &Rig| rig.spoken().iter().any(|l| l == changed);
        assert!(rig.settle_until(heard), "{:?}", rig.spoken());
        let row = focused(&rig);
        assert!(row.starts_with("notes.txt, changed, in work"), "{row}");
        let times = rig.spoken().iter().filter(|l| *l == changed).count();
        assert_eq!(times, 1, "said once");
        go(&mut rig, "a.txt");
        rig.press("f3");
        assert!(rig.f.app().viewer().is_none());
        assert!(focused(&rig).starts_with("a.txt, gone, in work"));
        let options = list_box(&rig).options;
        let row = options.iter().find(|o| o.0.starts_with("notes.txt"));
        let row = &row.unwrap().0;
        assert!(row.starts_with("notes.txt, changed, in work"), "{row}");
    }

    /// The setting that gives a screen reader the system's tree is the
    /// folder tree's alone.
    #[test]
    fn the_tree_setting_leaves_the_results_a_list_box() {
        let (_dir, work, there) = folders();
        let (app, runtime) = app_with(&work, &there, |options| {
            options.settings.tree.roles = TreeRoles::Tree;
        });
        let mut rig = Rig::over(app, runtime, SIZE, |f| {
            f.with_tree_platform(Platform::Windows)
        });
        results_here(&mut rig, "*.txt");
        assert_eq!(list_box(&rig).size, 4);
        focused(&rig);
    }

    /// A click moves the list's cursor and not the hidden folder's. A
    /// right click does the same and opens nothing: the window has no
    /// context menu.
    #[test]
    fn a_click_with_either_button_moves_the_lists_cursor_alone() {
        let (_dir, work, there) = folders();
        let mut rig = window(&work, &there);
        results_here(&mut rig, "*.txt");
        rig.press("home");
        let folder = beneath(&rig);
        let rows = list_box(&rig).options;
        for (button, at) in [(PointerButton::Primary, 2), (PointerButton::Secondary, 1)] {
            rig.click_with(button, Role::ListBoxOption, &rows[at].0, 1);
            assert_eq!(focused(&rig), rows[at].0);
            assert_eq!(beneath(&rig), folder);
            assert!(rig.dialog_name().is_none());
            assert!(rig.f.app().panel(Side::Left).shows_list());
        }
    }

    /// A double click is Enter. Tried on a folder's row alone: on a
    /// file's it would open the file.
    #[test]
    fn a_double_click_on_a_folder_goes_to_it() {
        let (_dir, work, there) = folders();
        let mut rig = window(&work, &there);
        results_here(&mut rig, "Photos");
        let row = list_box(&rig).options[0].0.clone();
        assert!(row.starts_with("Photos"), "{row}");
        rig.click(Role::ListBoxOption, &row, 2);
        assert!(rig.settle_until(|rig| list_box(rig).name == "Left panel, Photos"));
        assert!(!rig.f.app().panel(Side::Left).shows_list());
    }

    /// The preview's list box: its name, its options and its empty label.
    fn preview_box(rig: &Rig) -> (String, usize, Option<String>) {
        let list = rig.h.access_node(rig.panel_id(Side::Right)).unwrap();
        assert_eq!(list.role(), Role::ListBox);
        let options = list.children().filter(|n| n.role() == Role::ListBoxOption);
        let label = list.children().find(|n| n.role() == Role::Label);
        (name_of(&list), options.count(), label.map(|n| name_of(&n)))
    }

    /// A quick view that was on before the list opened is an empty list
    /// box while the list is there, its label the reason, and Tab does not
    /// go into it; the folder's file is back when the list is left (lane
    /// RP6).
    #[test]
    fn a_quick_view_already_on_shows_no_file_over_the_list() {
        let line = "No quick view over a list.";
        let (_dir, work, there) = folders();
        let mut rig = window(&work, &there);
        results_here(&mut rig, "a.txt");
        rig.press("backspace");
        assert!(rig.f.app_mut().focus_name(Side::Left, "notes.txt"));
        rig.refresh();
        rig.press("shift+f3");
        let shown = "Right panel, Preview, notes.txt";
        let shows = |rig: &Rig| list_boxes(rig).iter().any(|n| n.starts_with(shown));
        assert!(rig.settle_until(shows), "{:?}", rig.walk());
        rig.run(ids::SEARCH_RESULTS_HERE.as_str());
        for _ in 0..10 {
            rig.settle();
        }
        let empty = ("Right panel, Preview".to_owned(), 0, Some(line.to_owned()));
        assert_eq!(preview_box(&rig), empty);
        assert!(focused(&rig).starts_with("a.txt"));
        rig.press("tab");
        assert!(!rig.f.app().in_preview());
        assert!(focused(&rig).starts_with("a.txt"));
        assert_eq!(rig.said().last().unwrap().text, line);
        rig.press("backspace");
        assert!(rig.settle_until(shows), "{:?}", list_boxes(&rig));
        rig.press("tab");
        assert!(rig.f.app().in_preview());
        assert!(rig.focus_list().unwrap().0.starts_with(shown));
    }
}
