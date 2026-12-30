//! No ordinary document media query should be needed to refresh a scoped one.
use blitz_dom::{DocumentConfig, StyleThreading};
use blitz_html::HtmlDocument;
use blitz_traits::shell::{ColorScheme, Viewport};

#[test]
fn scoped_media_tracks_the_viewport_before_layout_and_after_late_assignment() {
    let viewport = |width| Viewport::new(width, 100, 1.0, ColorScheme::Light);
    let mut doc = HtmlDocument::from_html(
        r#"<!doctype html><style>
            :root { --compact: 32px }
            .item { width: 80px }
        </style>
        <div class="item" id="first"></div>
        <div class="item" id="late"></div>
        <div class="item" id="new"></div>
        <div class="item" id="outside"></div>"#,
        DocumentConfig {
            viewport: Some(viewport(479)),
            style_threading: StyleThreading::Sequential,
            ..DocumentConfig::default()
        },
    );
    let sheet = doc.make_author_stylesheet(
        ".item { width: 96px } @media (max-width: 480px) { .item { width: var(--compact) } }",
    );
    let scope = doc.create_selector_scope([sheet]).unwrap();
    let first = doc.create_selector_scope_instance(&scope).unwrap();
    let late = doc.create_selector_scope_instance(&scope).unwrap();
    let id = doc.get_element_by_id("first").unwrap();
    doc.set_node_selector_scope(id, id, &first).unwrap();

    // Simulate an initial configure arriving after setup but before first layout.
    doc.set_viewport(viewport(481));
    let new = doc.create_selector_scope_instance(&scope).unwrap();
    for (name, instance) in [("late", &late), ("new", &new)] {
        let id = doc.get_element_by_id(name).unwrap();
        doc.set_node_selector_scope(id, id, instance).unwrap();
    }

    for width in [481, 480, 479, 481] {
        doc.set_viewport(viewport(width));
        doc.resolve_at_time_origin();
        let measured = |name| {
            let id = doc.get_element_by_id(name).unwrap();
            doc.get_node(id).unwrap().final_layout().size.width
        };
        let expected = if width > 480 { 96.0 } else { 32.0 };
        for name in ["first", "late", "new"] {
            assert_eq!(measured(name), expected, "{name} at {width}px");
        }
        assert_eq!(measured("outside"), 80.0);
    }
}
