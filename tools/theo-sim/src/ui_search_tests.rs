//! Paramètres › Ajouter une émission (t-343): the screen over the fake feed
//! host of the simulator, driven by `bind_search` as the firmware will drive
//! it. The fake host knows `odys` (three shows, one followed), `zzz` (none),
//! `offline`, `panne` (fails), `lent` (never answers) and `rebelle` (a show
//! that cannot be followed). The test backend draws no text: rows and
//! messages are found by element id.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use theo_sim::{Backend, Scenario};

use super::*;
use crate::bind_search::{Search, TIMEOUT_PUSHES};
use crate::{SearchCopy, SearchScreen, SearchState, TextEdit, bind_keyboard};

/// The UI over a fake backend online since boot.
pub(super) struct Host {
    pub(super) ui: Ui,
    backend: Rc<RefCell<Backend>>,
    search: Rc<Search>,
}

impl Host {
    fn new() -> Self {
        Self::with(Scenario::Normal)
    }

    fn with(scenario: Scenario) -> Self {
        Self::sized(scenario, PORTRAIT)
    }

    /// Like `with`, in a window of `size`.
    pub(super) fn sized(scenario: Scenario, size: PhysicalSize) -> Self {
        let ui = Ui::with(vec![], &[], &[SHOW], size);
        let mut backend = Backend::new(scenario);
        backend.tick(Duration::from_secs(10));
        let backend = Rc::new(RefCell::new(backend));
        let pod = ui.window.global::<Pod>();
        bind_keyboard::connect_edit(&ui.window.global::<TextEdit>());
        bind_keyboard::connect_keys(&pod, &ui.window);
        let search = Search::install(&pod);
        Search::connect(&search, &backend, &ui.window);
        Self {
            ui,
            backend,
            search,
        }
    }

    /// `seconds` of fake time, then a push, as the simulator's tick does.
    pub(super) fn run(&self, seconds: u64) {
        self.backend.borrow_mut().tick(Duration::from_secs(seconds));
        self.push();
    }

    fn push(&self) {
        let pod = self.ui.window.global::<Pod>();
        self.search.push(&mut self.backend.borrow_mut(), &pod);
        mock_elapsed_time(Duration::ZERO);
    }

    /// Paramètres › Ajouter une émission, from the Accueil.
    pub(super) fn open(&self) {
        self.ui.open_settings();
        self.ui.tap_id("Settings::add-show", 0);
        self.push();
    }

    /// Types `text` (lowercase letters, digits and spaces) on the keyboard.
    fn type_text(&self, text: &str) {
        const GROUPS: [&str; 4] = ["abcdefghi", "jklmnopqr", "stuvwxyz", "1234567890"];
        let tap = |id: &str, nth: usize| {
            self.ui.tap_id(id, nth);
            for _ in 0..3 {
                mock_elapsed_time(Duration::from_millis(10));
            }
        };
        for c in text.chars() {
            if c == ' ' {
                tap("Keyboard::cell", 8);
                continue;
            }
            let (group, nth) = GROUPS
                .iter()
                .enumerate()
                .find_map(|(g, keys)| keys.chars().position(|k| k == c).map(|n| (g, n)))
                .unwrap_or_else(|| panic!("no key for {c:?}"));
            tap("Keyboard::cell", group);
            if group == 3 && nth == 9 {
                tap("Keyboard::second", 0);
            } else {
                tap("Keyboard::cell", nth);
            }
        }
    }

    /// Opens the screen, types `query` and taps ✓, then lets the answer come.
    pub(super) fn search(&self, query: &str) {
        self.open();
        self.type_text(query);
        self.ui.tap_id("Keyboard::ok", 0);
        self.push();
        self.run(2);
    }

    /// How many elements have the id `Search::<name>`.
    pub(super) fn count(&self, name: &str) -> usize {
        ElementHandle::find_by_element_id(&self.ui.window, &format!("Search::{name}")).count()
    }

    fn keyboard(&self) -> bool {
        ElementHandle::find_by_element_id(&self.ui.window, "Keyboard::ok").count() == 1
    }

    fn state(&self) -> SearchState {
        self.ui.window.global::<Pod>().get_search_state()
    }

    fn screen(&self) -> SearchScreen<'_> {
        self.ui.window.global::<SearchScreen>()
    }

    fn queries(&self) -> Vec<String> {
        self.backend.borrow().search_queries().to_vec()
    }

    fn shows(&self) -> usize {
        self.backend.borrow().shows().len()
    }

    /// A tap on the row of the `nth` result.
    fn tap_row(&self, nth: usize) {
        self.ui.tap_id("Search::row", nth);
        self.push();
    }

    /// The Library's shows as the UI lists them after a push of the backend.
    fn library(&self) -> usize {
        self.ui.push_backend(&self.backend.borrow());
        self.ui.window.global::<Pod>().get_shows().row_count()
    }
}

#[test]
fn add_show_row_opens_search() {
    let host = Host::new();
    host.open();

    assert_that!(host.keyboard()).is_true();
    assert_that!(host.screen().get_asking()).is_true();
    // A password keyboard has an eye; this one is not secret.
    assert_that!(ElementHandle::find_by_element_id(&host.ui.window, "Keyboard::eye").count())
        .is_equal_to(0);
    host.ui.boot(); // Empty query: ✓ is not ready.
    assert_that!(host.queries()).is_empty();
}

#[test]
fn search_submits_on_ok_and_boot() {
    let host = Host::new();
    host.open();
    host.type_text("odys");
    assert_that!(host.screen().get_query()).is_equal_to(SharedString::from("odys"));
    host.ui.tap_id("Keyboard::ok", 0);
    host.push();
    assert_that!(host.queries()).is_equal_to(vec!["odys".to_owned()]);
    assert_that!(host.keyboard()).is_false();
}

#[test]
fn search_submits_on_boot() {
    let host = Host::new();
    host.open();
    host.type_text("odys");
    host.ui.boot();
    host.push();
    assert_that!(host.queries()).is_equal_to(vec!["odys".to_owned()]);
    assert_that!(host.state()).is_equal_to(SearchState::Searching);
}

#[test]
fn search_blank_or_empty_query_is_not_ready() {
    let host = Host::new();
    host.open();
    host.ui.tap_id("Keyboard::ok", 0);
    host.type_text("  ");
    host.ui.tap_id("Keyboard::ok", 0);
    host.ui.boot();

    assert_that!(host.queries()).is_empty();
    assert_that!(host.keyboard()).is_true();
}

#[test]
fn search_shows_rows_and_followed() {
    let host = Host::new();
    host.search("odys");

    assert_that!(host.state()).is_equal_to(SearchState::Done);
    assert_that!(host.count("row")).is_equal_to(3);
    let rows = host.ui.window.global::<Pod>().get_search_results();
    let followed: Vec<bool> = rows.iter().map(|r| r.followed).collect();
    assert_that!(followed).is_equal_to(vec![false, false, true]);
    // « Suivie » is not tappable: nothing changes.
    let before = host.shows();
    host.tap_row(2);
    assert_that!(host.shows()).is_equal_to(before);
    assert_that!(host.ui.window.global::<Pod>().get_follow_failed()).is_false();
    // « Ajouter » follows.
    host.tap_row(0);
    assert_that!(host.shows()).is_equal_to(before + 1);
}

#[test]
fn search_empty_answer_shows_message() {
    let host = Host::new();
    host.search("zzz");

    assert_that!(host.state()).is_equal_to(SearchState::Done);
    assert_that!(host.count("none")).is_equal_to(1);
    assert_that!(host.count("row")).is_equal_to(0);
}

#[test]
fn search_copy_is_the_agreed_wording() {
    let host = Host::new();
    let copy = host.ui.window.global::<SearchCopy>();
    let words = [
        (copy.invoke_title(), "Ajouter une émission"),
        (copy.invoke_submit(), "Rechercher"),
        (copy.invoke_searching(), "Recherche…"),
        (copy.invoke_add(), "Ajouter"),
        (copy.invoke_followed(), "Suivie"),
        (copy.invoke_none(), "Aucune émission trouvée"),
        (
            copy.invoke_offline(),
            "Pas de Wi-Fi : connecte le pod dans Paramètres › Wi-Fi",
        ),
        (copy.invoke_failed(), "La recherche n'a pas abouti"),
        (
            copy.invoke_no_time(),
            "Le pod n'a pas l'heure : branche-le à l'ordinateur",
        ),
        (copy.invoke_retry(), "Réessayer"),
        (
            copy.invoke_follow_failed(),
            "Impossible d'ajouter l'émission",
        ),
    ];
    for (shown, wanted) in words {
        assert_that!(shown.to_string()).is_equal_to(wanted.to_owned());
    }
}

#[test]
fn search_offline_shows_wifi_hint() {
    let host = Host::new();
    host.search("offline");

    assert_that!(host.state()).is_equal_to(SearchState::Offline);
    assert_that!(host.count("offline")).is_equal_to(1);
    assert_that!(host.count("retry")).is_equal_to(0);
}

#[test]
fn search_without_wifi_is_offline_at_once() {
    let host = Host::new();
    host.backend.borrow_mut().set_wifi(false);
    host.run(10);
    host.open();
    host.type_text("odys");
    host.ui.boot();
    host.push();

    assert_that!(host.state()).is_equal_to(SearchState::Offline);
    assert_that!(host.count("offline")).is_equal_to(1);
    assert_that!(host.queries()).is_empty();
}

#[test]
fn search_failed_offers_retry() {
    let host = Host::new();
    host.search("panne");

    assert_that!(host.state()).is_equal_to(SearchState::Failed);
    assert_that!(host.count("failed")).is_equal_to(1);
    host.ui.tap_id("Search::retry", 0);
    host.push();
    assert_that!(host.queries()).is_equal_to(vec!["panne".to_owned(), "panne".to_owned()]);
    assert_that!(host.state()).is_equal_to(SearchState::Searching);
    assert_that!(host.count("searching")).is_equal_to(1);
}

// Regression (t-454): a search without a trusted time said « La recherche
// n'a pas abouti » instead of asking for the time.
#[test]
fn search_without_time_says_so_and_offers_retry() {
    let host = Host::new();
    host.search("heure");

    assert_that!(host.state()).is_equal_to(SearchState::NoTime);
    assert_that!(host.count("no-time")).is_equal_to(1);
    assert_that!(host.count("failed")).is_equal_to(0);
    host.ui.tap_id("Search::no-time-retry", 0);
    host.push();
    assert_that!(host.queries()).is_equal_to(vec!["heure".to_owned(), "heure".to_owned()]);
}

#[test]
fn search_never_answered_fails_after_timeout() {
    let host = Host::new();
    host.search("lent");
    assert_that!(host.state()).is_equal_to(SearchState::Searching);
    assert_that!(host.count("searching")).is_equal_to(1);

    for _ in 0..TIMEOUT_PUSHES {
        host.push();
    }
    assert_that!(host.state()).is_equal_to(SearchState::Failed);
    assert_that!(host.count("failed")).is_equal_to(1);
    assert_that!(host.count("retry")).is_equal_to(1);
}

#[test]
fn follow_marks_row_followed() {
    let host = Host::new();
    host.search("odys");
    host.tap_row(1);

    let rows = host.ui.window.global::<Pod>().get_search_results();
    let followed: Vec<bool> = rows.iter().map(|r| r.followed).collect();
    assert_that!(followed).is_equal_to(vec![false, true, true]);
}

#[test]
fn follow_twice_keeps_one_show() {
    let host = Host::new();
    let before = host.library();
    host.search("odys");
    host.tap_row(0);
    host.tap_row(0);

    assert_that!(host.library()).is_equal_to(before + 1);
}

#[test]
fn follow_failure_shows_notice_until_next_search() {
    let host = Host::new();
    host.search("rebelle");
    host.tap_row(0);
    let pod = host.ui.window.global::<Pod>();
    assert_that!(pod.get_follow_failed()).is_true();
    assert_that!(host.count("follow-failed")).is_equal_to(1);
    // The row stays followable.
    assert_that!(pod.get_search_results().row_data(0).map(|r| r.followed)).is_equal_to(Some(false));

    host.ui.pwr(); // The answer is shown: PWR leaves for Paramètres.
    host.ui.tap_id("Settings::add-show", 0);
    host.push();
    host.type_text("zzz");
    host.ui.boot();
    host.push();
    assert_that!(pod.get_follow_failed()).is_false();
}

#[test]
fn pwr_returns_to_settings_keeping_results_until_left() {
    let host = Host::new();
    host.search("odys");
    // Tapping the query brings the keyboard back, the text kept.
    host.ui.tap_id("Search::field", 0);
    assert_that!(host.keyboard()).is_true();
    assert_that!(host.screen().get_query()).is_equal_to(SharedString::from("odys"));
    // PWR: the keyboard back to the answer, which is still there.
    host.ui.pwr();
    assert_that!(host.keyboard()).is_false();
    assert_that!(host.count("row")).is_equal_to(3);
    // PWR: Paramètres.
    host.ui.pwr();
    assert_that!(host.count("row")).is_equal_to(0);
    host.ui.boot(); // Paramètres: nothing.
    assert_that!(host.queries()).is_equal_to(vec!["odys".to_owned()]);
    // Back in: a clean screen, the keyboard on an empty field.
    host.ui.tap_id("Settings::add-show", 0);
    host.push();
    assert_that!(host.keyboard()).is_true();
    assert_that!(host.screen().get_query()).is_equal_to(SharedString::new());
    assert_that!(host.count("row")).is_equal_to(0);
}

#[test]
fn pwr_before_any_search_goes_back_to_settings_then_home() {
    let host = Host::new();
    host.open();
    host.ui.pwr(); // Paramètres.
    assert_that!(host.keyboard()).is_false();
    host.ui.pwr(); // The Accueil.
    host.ui.boot(); // Podcasts.
    host.ui.boot(); // The show.

    assert_that!(host.ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

// Regression (t-343): the title is clamped to two lines inside the row.
#[test]
fn search_long_title_is_clamped_to_two_lines_inside_the_row() {
    let host = Host::new();
    host.search("odys");

    let find = |id: &str, nth: usize| {
        ElementHandle::find_by_element_id(&host.ui.window, id)
            .nth(nth)
            .unwrap_or_else(|| panic!("no {id} #{nth}"))
    };
    let (title, row) = (find("Search::title", 1), find("Search::row", 1));
    // Nunito 26 px has a 36 px line: two lines are at most 72 px.
    assert_that!(title.size().height).is_less_than_or_equal_to(72.0);
    assert_that!(title.size().height).is_less_than_or_equal_to(row.size().height);
    let bottom = title.absolute_position().y + title.size().height;
    assert_that!(bottom).is_less_than_or_equal_to(row.absolute_position().y + row.size().height);
}

// Regression (t-343): the query sent to the backend is trimmed.
#[test]
fn search_trims_the_query_before_the_backend() {
    let host = Host::new();
    host.search("  odys  ");

    assert_that!(host.queries()).is_equal_to(vec!["odys".to_string()]);
    assert_that!(host.state()).is_equal_to(SearchState::Done);
}

// Regression (t-451): the retry button keeps its natural width, inside the
// screen; unset, it took the list's whole width from its `x`.
#[test]
fn search_retry_button_fits_inside_the_screen() {
    // `Theme.list-margin`: the list's side margin.
    const LIST_MARGIN: f32 = 8.0;
    let host = Host::new();
    host.search("panne");
    assert_that!(host.state()).is_equal_to(SearchState::Failed);

    let retry = ElementHandle::find_by_element_id(&host.ui.window, "Search::retry")
        .next()
        .unwrap_or_else(|| panic!("no Search::retry"));
    let screen = PORTRAIT.width as f32;
    let width = retry.size().width;
    assert_that!(width).is_greater_than(0.0);
    assert_that!(width).is_less_than(screen / 2.0);
    let right = retry.absolute_position().x + width;
    assert_that!(right).is_less_than_or_equal_to(screen - LIST_MARGIN);
}
