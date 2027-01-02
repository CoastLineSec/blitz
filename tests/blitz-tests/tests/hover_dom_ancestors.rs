//! `:hover` and `:active` propagate along DOM ancestors, not the box tree, so
//! elements that the box tree skips (e.g. `display:contents` wrappers, inline
//! ancestors of an atomic inline box) still match.

use blitz_dom::{DocumentConfig, NodeId};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

fn make_doc(html: &str) -> HtmlDocument {
    let mut doc = HtmlDocument::from_html(
        html,
        DocumentConfig {
            viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider) as _),
            ..Default::default()
        },
    );
    doc.resolve_at_time_origin();
    doc
}

fn node_id(doc: &HtmlDocument, selector: &str) -> NodeId {
    doc.query_selector(selector).unwrap().expect(selector)
}

fn is_hovered(doc: &HtmlDocument, id: NodeId) -> bool {
    doc.get_node(id).unwrap().is_hovered()
}

fn is_active(doc: &HtmlDocument, id: NodeId) -> bool {
    doc.get_node(id).unwrap().is_active()
}

#[test]
fn geometric_clip_skips_the_whole_stack_but_not_the_underlying_target() {
    let mut doc = make_doc(
        r#"<!DOCTYPE html><style>
        body{margin:0} div{position:absolute;left:40px;top:40px;width:80px;height:40px}
        #front{clip-path:inset(0 60% 0 0)}
        #inner{left:0;top:0;z-index:3;mask-image:linear-gradient(transparent,transparent)}
        </style><div id="under"></div><div id="front"><div id="inner"></div></div>"#,
    );
    let inner = node_id(&doc, "#inner");
    let front = node_id(&doc, "#front");
    let under = node_id(&doc, "#under");
    doc.set_hover_to(48.0, 60.0);
    assert_eq!(doc.get_hover_node_id(), Some(inner));
    assert!(is_hovered(&doc, front));
    doc.set_hover_to(112.0, 60.0);
    assert_eq!(doc.get_hover_node_id(), Some(under));
    assert!(!is_hovered(&doc, front));
    assert!(!is_hovered(&doc, inner));

    // Re-resolve without moving the mouse. Leave the same hover chain intact
    // for a transparent mask, but not for an empty geometric intersection.
    doc.set_style_property(front, "clip-path", "none");
    doc.resolve_at_time_origin();
    assert_eq!(doc.get_hover_node_id(), Some(inner));
    doc.set_style_property(front, "clip-path", "inset(0 50% 0 0)");
    doc.set_style_property(inner, "clip-path", "inset(0 0 0 60%)");
    doc.resolve_at_time_origin();
    assert_eq!(doc.get_hover_node_id(), Some(under));
    doc.set_hover_to(48.0, 60.0);
    assert_eq!(doc.get_hover_node_id(), Some(front));
}

#[test]
fn geometric_clip_stays_local_while_transformed_contents_scroll() {
    let mut doc = make_doc(
        r#"<!DOCTYPE html><style>
        body{margin:0} #under,#port{position:absolute;left:40px;top:40px;width:120px;height:120px}
        #port{width:60px;height:60px;overflow:hidden;transform-origin:0 0;transform:scale(2);
              clip-path:inset(0 0 50% 0)}
        #padding{height:60px} #box{height:20px} #after{height:100px}
        </style><div id="under"></div><div id="port">
        <div id="padding"></div><div id="box"></div><div id="after"></div></div>"#,
    );
    let port = node_id(&doc, "#port");
    // The box moves from y=160 to y=60 in viewport CSS px. The clip still ends at 100.
    doc.set_hover_to(70.0, 88.0);
    assert_eq!(doc.get_hover_node_id(), Some(node_id(&doc, "#padding")));
    doc.scroll_to(port, 0.0, 50.0, blitz_dom::ScrollBehavior::Instant);
    doc.resolve_at_time_origin();
    assert_eq!(doc.get_hover_node_id(), Some(node_id(&doc, "#box")));
    doc.set_hover_to(70.0, 112.0);
    assert_eq!(doc.get_hover_node_id(), Some(node_id(&doc, "#under")));
}

#[test]
fn geometric_clip_includes_rounded_overflow_and_positioned_clip_rect() {
    let mut doc = make_doc(
        r#"<!DOCTYPE html><style>
        body{margin:0} div{position:absolute;width:100px;height:100px}
        #ring{border-radius:50%;overflow:hidden}
        #box{clip:rect(0,60px,auto,0)}
        </style><div id="under"></div><div id="ring"><div id="box"></div></div>"#,
    );
    for (x, y, expected) in [(50., 50., "#box"), (80., 50., "#ring"), (5., 5., "#under")] {
        doc.set_hover_to(x, y);
        assert_eq!(
            doc.get_hover_node_id(),
            Some(node_id(&doc, expected)),
            "{x},{y}"
        );
    }
}

#[test]
fn hover_propagates_to_display_contents_ancestor() {
    let mut doc = make_doc(
        r#"<!DOCTYPE html><html><body style="margin:0">
        <div id="wrapper" style="display:contents"><div id="inner" style="height:50px"></div></div>
        </body></html>"#,
    );
    let wrapper = node_id(&doc, "#wrapper");
    let inner = node_id(&doc, "#inner");

    doc.set_hover_to(10.0, 10.0);
    assert_eq!(doc.get_hover_node_id(), Some(inner));
    assert!(is_hovered(&doc, inner));
    assert!(is_hovered(&doc, wrapper));

    doc.set_hover_to(10.0, 200.0);
    assert!(!is_hovered(&doc, inner));
    assert!(!is_hovered(&doc, wrapper));
}

#[test]
fn hover_and_active_propagate_to_inline_ancestors_of_inline_box() {
    let mut doc = make_doc(
        r#"<!DOCTYPE html><html><body style="margin:0">
        <p id="p" style="margin:0"><a id="a" href="/link"><span id="icon" style="display:inline-block;width:30px;height:30px"></span></a></p>
        </body></html>"#,
    );
    let ids = [
        node_id(&doc, "#p"),
        node_id(&doc, "#a"),
        node_id(&doc, "#icon"),
    ];

    doc.set_hover_to(10.0, 10.0);
    assert_eq!(doc.get_hover_node_id(), Some(ids[2]));
    for id in ids {
        assert!(is_hovered(&doc, id));
    }

    doc.active_node();
    for id in ids {
        assert!(is_active(&doc, id));
    }
    doc.unactive_node();
    for id in ids {
        assert!(!is_active(&doc, id));
    }

    doc.set_hover_to(10.0, 200.0);
    for id in ids {
        assert!(!is_hovered(&doc, id));
    }
}
