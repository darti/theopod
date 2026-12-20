use std::time::Duration;

use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
use speculoos::prelude::*;
use theo_sim::Scenario;

use super::*;

/// A window, a backend online (joined to Maison-Box) and the binding.
fn setup() -> (MainWindow, Rc<RefCell<fake::Backend>>, Rc<Search>) {
    // `set_platform` holds per thread; each test runs on its own thread.
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .expect("install the testing backend");
    let window = MainWindow::new().expect("create the main window");
    let backend = Rc::new(RefCell::new(fake::Backend::new(Scenario::Normal)));
    backend.borrow_mut().tick(Duration::from_secs(10));
    let search = Search::install(&window.global::<Pod>());
    Search::connect(&search, &backend, &window);
    (window, backend, search)
}

/// `seconds` of fake time, then one push.
fn run(window: &MainWindow, backend: &Rc<RefCell<fake::Backend>>, search: &Search, seconds: u64) {
    backend.borrow_mut().tick(Duration::from_secs(seconds));
    search.push(&mut backend.borrow_mut(), &window.global::<Pod>());
}

#[test]
fn bind_search_writes_searching_at_once_then_the_answer() {
    let (window, backend, search) = setup();
    let pod = window.global::<Pod>();
    pod.invoke_search("odys".into());
    assert_that!(pod.get_search_state()).is_equal_to(SearchState::Searching);
    assert_that!(search.rows().len()).is_equal_to(0);

    run(&window, &backend, &search, 2);

    assert_that!(pod.get_search_state()).is_equal_to(SearchState::Done);
    assert_that!(search.rows().len()).is_equal_to(3);
}

#[test]
fn bind_search_offline_radio_answers_offline_without_a_request() {
    let (window, backend, search) = setup();
    backend.borrow_mut().set_wifi(false);
    backend.borrow_mut().tick(Duration::from_secs(10));
    let pod = window.global::<Pod>();
    pod.invoke_search("odys".into());

    assert_that!(pod.get_search_state()).is_equal_to(SearchState::Offline);
    run(&window, &backend, &search, 2);
    assert_that!(pod.get_search_state()).is_equal_to(SearchState::Offline);
}

#[test]
fn bind_search_no_time_answer_shows_no_time() {
    let (window, backend, search) = setup();
    let pod = window.global::<Pod>();
    pod.invoke_search("heure".into());
    run(&window, &backend, &search, 2);
    assert_that!(pod.get_search_state()).is_equal_to(SearchState::NoTime);
}

#[test]
fn bind_search_blank_query_is_ignored() {
    let (window, _backend, _search) = setup();
    let pod = window.global::<Pod>();
    pod.invoke_search("   ".into());
    assert_that!(pod.get_search_state()).is_equal_to(SearchState::Idle);
}

#[test]
fn bind_search_unanswered_query_fails_after_the_timeout_pushes() {
    let (window, backend, search) = setup();
    let pod = window.global::<Pod>();
    pod.invoke_search("lent".into());
    for _ in 0..TIMEOUT_PUSHES {
        search.push(&mut backend.borrow_mut(), &pod);
    }
    assert_that!(pod.get_search_state()).is_equal_to(SearchState::Searching);
    search.push(&mut backend.borrow_mut(), &pod);
    assert_that!(pod.get_search_state()).is_equal_to(SearchState::Failed);
}

#[test]
fn bind_search_follow_marks_the_row_and_failure_sets_the_flag() {
    let (window, backend, search) = setup();
    let pod = window.global::<Pod>();
    pod.invoke_search("odys".into());
    run(&window, &backend, &search, 2);
    let open = search
        .rows()
        .into_iter()
        .find(|r| !r.followed)
        .expect("a row");
    pod.invoke_follow_show(open.feed.clone());
    assert_that!(search.rows().iter().filter(|r| r.followed).count()).is_equal_to(2);
    assert_that!(pod.get_follow_failed()).is_false();

    pod.invoke_search("rebelle".into());
    run(&window, &backend, &search, 2);
    pod.invoke_follow_show(search.rows()[0].feed.clone());
    assert_that!(pod.get_follow_failed()).is_true();
    assert_that!(search.rows()[0].followed).is_false();
    pod.invoke_search("odys".into());
    assert_that!(pod.get_follow_failed()).is_false();
}
