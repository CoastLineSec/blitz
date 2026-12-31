//! Moving the focus changes what is painted, because the focus is styled
//! (`:focus`). A keyboard focus change touches neither layout nor content, so
//! unless the focus change itself asks for a frame, nothing does, and the
//! previous focus styling stays on screen until an unrelated event brings a
//! redraw along.

use blitz_dom::{Document, DocumentConfig, FocusSource, NodeId};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::{
    events::{BlitzKeyEvent, KeyState, UiEvent, UiEventData},
    shell::{ColorScheme, ShellProvider, Viewport},
};
use keyboard_types::{Code, Key, Location, Modifiers, NamedKey};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Default)]
struct RecordingShell {
    redraws: AtomicUsize,
}
impl ShellProvider for RecordingShell {
    fn request_redraw(&self) {
        self.redraws.fetch_add(1, Ordering::Relaxed);
    }
}
impl RecordingShell {
    fn take_redraws(&self) -> usize {
        self.redraws.swap(0, Ordering::Relaxed)
    }
}

const HTML: &str = r#"
    <html><body>
        <input id="first" type="text">
        <input id="second" type="text">
    </body></html>
"#;

fn make_doc() -> (HtmlDocument, Arc<RecordingShell>) {
    let shell = Arc::new(RecordingShell::default());
    let mut doc = HtmlDocument::from_html(
        HTML,
        DocumentConfig {
            viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            shell_provider: Some(shell.clone() as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    (doc, shell)
}

fn node_id(doc: &HtmlDocument, selector: &str) -> NodeId {
    doc.query_selector(selector).unwrap().expect(selector)
}

fn tab_key_event() -> BlitzKeyEvent {
    BlitzKeyEvent {
        key: Key::Named(NamedKey::Tab),
        code: Code::Tab,
        modifiers: Modifiers::empty(),
        location: Location::Standard,
        is_auto_repeating: false,
        is_composing: false,
        state: KeyState::Pressed,
        text: None,
    }
}

#[test]
fn tab_selection_matches_focus_visible() {
    let (mut doc, _) = make_doc();
    doc.handle_ui_event(UiEvent::untimed(UiEventData::KeyDown(tab_key_event())));
    doc.resolve_at_time_origin();
    assert!(doc.query_selector("#first:focus").unwrap().is_some());
    assert!(
        doc.query_selector("#first:focus-visible")
            .unwrap()
            .is_some()
    );
}

#[test]
fn changing_only_the_indication_restyles_without_transferring_focus() {
    let shell = Arc::new(RecordingShell::default());
    let mut doc = HtmlDocument::from_html(
        "<style>button {box-sizing:border-box} button:focus {width:64px} button:focus-visible {width:96px}
         section:focus-within {width:180px}</style>
         <section><button>Test</button></section>",
        DocumentConfig {
            viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Light)),
            shell_provider: Some(shell.clone() as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    let id = node_id(&doc, "button");
    let parent = node_id(&doc, "section");
    assert!(doc.set_focus_to_with_source(id, FocusSource::Pointer));
    doc.resolve_at_time_origin();
    assert!(!matches_visible(&doc, id));
    while doc.pop_pending_event().is_some() {}
    shell.take_redraws();
    for (source, visible) in [(FocusSource::Keyboard, true), (FocusSource::Pointer, false)] {
        assert!(doc.set_focus_to_with_source(id, source));
        assert!(!doc.set_focus_to_with_source(id, source));
        assert_eq!(shell.take_redraws(), 1);
        doc.resolve_at_time_origin();
        assert_eq!(doc.get_focussed_node_id(), Some(id));
        assert_eq!(node_id(&doc, "button:focus"), id);
        assert_eq!(matches_visible(&doc, id), visible);
        assert_eq!(node_id(&doc, "section:focus-within"), parent);
        assert_eq!(
            doc.get_node(parent).unwrap().final_layout().size.width,
            180.
        );
        assert_eq!(
            doc.get_node(id).unwrap().final_layout().size.width,
            if visible { 96. } else { 64. }
        );
        assert!(
            !doc.has_pending_events(),
            "a cue change is not a focus or activation event"
        );
    }
    doc.set_focus_to_with_source(id, FocusSource::Keyboard);
    doc.clear_focus();
    assert!(!matches_visible(&doc, id));
    assert!(doc.query_selector(":focus-within").unwrap().is_none());
}

fn matches_visible(doc: &HtmlDocument, id: NodeId) -> bool {
    doc.query_selector("button:focus-visible").unwrap() == Some(id)
}

#[test]
fn focusing_a_node_requests_a_redraw() {
    let (mut doc, shell) = make_doc();
    let first = node_id(&doc, "#first");
    shell.take_redraws();

    assert!(doc.set_focus_to(first));
    assert_eq!(shell.take_redraws(), 1);
}

#[test]
fn refocusing_the_same_node_requests_nothing() {
    let (mut doc, shell) = make_doc();
    let first = node_id(&doc, "#first");
    doc.set_focus_to(first);
    shell.take_redraws();

    assert!(!doc.set_focus_to(first));
    assert_eq!(shell.take_redraws(), 0);
}

#[test]
fn blurring_requests_a_redraw() {
    let (mut doc, shell) = make_doc();
    let first = node_id(&doc, "#first");
    doc.set_focus_to(first);
    shell.take_redraws();

    doc.clear_focus();
    assert_eq!(shell.take_redraws(), 1);

    // Nothing was focused, so nothing changed on screen.
    doc.clear_focus();
    assert_eq!(shell.take_redraws(), 0);
}

#[test]
fn tabbing_to_the_next_node_requests_a_redraw() {
    let (mut doc, shell) = make_doc();
    let first = node_id(&doc, "#first");
    doc.set_focus_to(first);
    shell.take_redraws();

    doc.handle_ui_event(UiEvent::untimed(UiEventData::KeyDown(tab_key_event())));

    assert_eq!(doc.get_focussed_node_id(), Some(node_id(&doc, "#second")));
    assert_eq!(shell.take_redraws(), 1);
}
