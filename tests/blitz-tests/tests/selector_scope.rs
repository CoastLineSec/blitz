use anyrender::render_to_buffer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::NodeId;
use blitz_dom::{DocumentConfig, SelectorRelations, SelectorScopeError, SelectorScopeInstance};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_paint::paint_scene;
use blitz_traits::shell::{ColorScheme, Viewport};
use std::sync::Arc;

const WIDTH: u32 = 480;
const HEIGHT: u32 = 240;

fn document(html: &str) -> HtmlDocument {
    HtmlDocument::from_html(
        html,
        DocumentConfig {
            viewport: Some(Viewport::new(WIDTH, HEIGHT, 1.0, ColorScheme::Light)),
            html_parser_provider: Some(Arc::new(HtmlProvider)),
            ..DocumentConfig::default()
        },
    )
}

fn node(document: &HtmlDocument, selector: &str) -> NodeId {
    document
        .query_selector(selector)
        .unwrap()
        .unwrap_or_else(|| panic!("selector {selector} should match"))
}

fn relations(
    parent: Option<NodeId>,
    previous_sibling: Option<NodeId>,
    next_sibling: Option<NodeId>,
    first_child: Option<NodeId>,
) -> SelectorRelations {
    SelectorRelations {
        parent,
        previous_sibling,
        next_sibling,
        first_child,
    }
}

fn assign_scope(
    document: &mut HtmlDocument,
    instance: &SelectorScopeInstance,
    root: NodeId,
    nodes: &[NodeId],
) {
    for &node in nodes {
        document
            .set_node_selector_scope(node, root, instance)
            .unwrap();
    }
}

fn render(document: &mut HtmlDocument) -> Vec<u8> {
    render_to_buffer::<VelloCpuImageRenderer, _>(
        |scene| paint_scene(scene, document.as_mut(), 1.0, WIDTH, HEIGHT, 0, 0),
        WIDTH,
        HEIGHT,
    )
}

fn center_for(document: &HtmlDocument, node_id: NodeId) -> (f32, f32) {
    let node = document.get_node(node_id).unwrap();
    let position = node.absolute_position(0.0, 0.0);
    (
        position.x + node.final_layout().size.width / 2.0,
        position.y + node.final_layout().size.height / 2.0,
    )
}

fn pixel_for(document: &HtmlDocument, pixels: &[u8], node_id: NodeId) -> [u8; 4] {
    let (x, y) = center_for(document, node_id);
    let x = x as usize;
    let y = y as usize;
    let index = (y * WIDTH as usize + x) * 4;
    [
        pixels[index],
        pixels[index + 1],
        pixels[index + 2],
        pixels[index + 3],
    ]
}

fn visibility(document: &HtmlDocument, node_id: NodeId) -> String {
    document
        .get_node(node_id)
        .unwrap()
        .primary_styles()
        .map(|styles| format!("{:?}", styles.get_inherited_box().visibility))
        .unwrap()
}

fn opacity(document: &HtmlDocument, node_id: NodeId) -> f32 {
    document
        .get_node(node_id)
        .unwrap()
        .primary_styles()
        .map(|styles| styles.get_effects().opacity)
        .unwrap()
}

#[test]
fn default_document_matching_and_interaction_remain_global() {
    let mut document = document(
        r#"
        <style>
          html, body { margin: 0; }
          body { display: flex; flex-wrap: wrap; }
          * { min-width: 20px; min-height: 20px; }
          .shared { background: rgb(255, 0, 0); }
          .wrapper .descendant { background: rgb(0, 0, 255); }
          .wrapper > .child { background: rgb(0, 255, 0); }
          [data-role="value"] { background: rgb(0, 255, 255); }
          div.specificity[data-specificity="yes"] { background: rgb(18, 52, 86); }
          .source-order { background: rgb(17, 17, 17); }
          .source-order { background: rgb(34, 34, 34); }
          .interactive { background: rgb(0, 0, 255); }
          .interactive:hover { background: rgb(255, 128, 0); }
          .interactive:active { background: rgb(128, 0, 128); }
          .inline { background: rgb(255, 0, 0); }
        </style>
        <div class="shared"></div>
        <section class="wrapper">
          <div class="descendant"></div>
          <div class="child"></div>
        </section>
        <div data-role="value"></div>
        <div class="specificity" data-specificity="yes"></div>
        <div class="source-order"></div>
        <div class="inline" style="background:rgb(0,255,0)"></div>
        <button class="interactive"></button>
        <div style="visibility:hidden"><span id="inherited"></span></div>
        "#,
    );
    document.resolve_at_time_origin();

    let shared = node(&document, ".shared");
    let descendant = node(&document, ".descendant");
    let child = node(&document, ".child");
    let attribute = node(&document, "[data-role=value]");
    let specificity = node(&document, ".specificity");
    let source_order = node(&document, ".source-order");
    let inline = node(&document, ".inline");
    let interactive = node(&document, ".interactive");
    let inherited = node(&document, "#inherited");
    let pixels = render(&mut document);

    assert_eq!(pixel_for(&document, &pixels, shared), [255, 0, 0, 255]);
    assert_eq!(pixel_for(&document, &pixels, descendant), [0, 0, 255, 255]);
    assert_eq!(pixel_for(&document, &pixels, child), [0, 255, 0, 255]);
    assert_eq!(pixel_for(&document, &pixels, attribute), [0, 255, 255, 255]);
    assert_eq!(
        pixel_for(&document, &pixels, specificity),
        [18, 52, 86, 255]
    );
    assert_eq!(
        pixel_for(&document, &pixels, source_order),
        [34, 34, 34, 255]
    );
    assert_eq!(pixel_for(&document, &pixels, inline), [0, 255, 0, 255]);
    assert_eq!(visibility(&document, inherited), "Hidden");

    let (x, y) = center_for(&document, interactive);
    assert!(document.set_hover_to(x, y));
    document.resolve_at_time_origin();
    let pixels = render(&mut document);
    assert_eq!(
        pixel_for(&document, &pixels, interactive),
        [255, 128, 0, 255]
    );

    assert!(document.active_node());
    document.resolve_at_time_origin();
    let pixels = render(&mut document);
    assert_eq!(
        pixel_for(&document, &pixels, interactive),
        [128, 0, 128, 255]
    );
}

#[test]
fn scoped_rules_use_owned_selector_relations_and_rendered_inheritance() {
    let mut document = document(
        r#"
        <style>
          html, body { margin: 0; }
          body { display: flex; flex-wrap: wrap; }
          .shared { width: 24px; height: 24px; background: rgb(255, 0, 0); }
          .root-wrapper > .root-projected { background: rgb(255, 64, 64); }
        </style>
        <main id="root-wrapper" class="root-wrapper">
          <div id="root-shared" class="shared"></div>
          <section id="outer-a" class="outer-wrapper">
            <div id="outer-a-shared" class="shared outer-child"></div>
            <div id="outer-a-fallback" class="shared fallback"></div>
            <section id="inner" class="inner-wrapper">
              <div id="inner-shared" class="shared inner-child"></div>
              <div id="outer-projected" class="shared projected-outer"></div>
              <div id="root-projected" class="shared root-projected"></div>
            </section>
            <button id="outer-interactive" class="shared interactive"></button>
          </section>
          <section id="outer-b" class="outer-wrapper">
            <div id="outer-b-shared" class="shared outer-child"></div>
            <button id="outer-peer" class="shared interactive"></button>
          </section>
        </main>
        "#,
    );

    let outer_sheet = document.make_author_stylesheet(
        r#"
        * { min-width: 24px; min-height: 24px; }
        .shared { background: rgb(0, 0, 255); }
        .outer-wrapper .fallback { background: rgb(0, 64, 255); }
        .outer-wrapper > .outer-child { background: rgb(0, 128, 255); }
        [class~="projected-outer"] { background: rgb(0, 192, 255); }
        .outer-wrapper .inner-child { background: rgb(255, 255, 0); }
        .interactive:hover { background: rgb(255, 128, 0); }
        .interactive:active { background: rgb(128, 0, 128); }
        "#,
    );
    let inner_sheet = document.make_author_stylesheet(
        r#"
        * { min-width: 24px; min-height: 24px; }
        .shared { background: rgb(0, 255, 0); }
        .inner-wrapper > .inner-child { background: rgb(64, 255, 64); }
        .inner-wrapper .projected-outer { background: rgb(255, 255, 0); }
        .inner-wrapper .root-projected { background: rgb(255, 255, 0); }
        "#,
    );
    let outer_scope = document.create_selector_scope([outer_sheet]).unwrap();
    let inner_scope = document.create_selector_scope([inner_sheet]).unwrap();
    let outer_a_instance = document
        .create_selector_scope_instance(&outer_scope)
        .unwrap();
    let outer_b_instance = document
        .create_selector_scope_instance(&outer_scope)
        .unwrap();
    let inner_instance = document
        .create_selector_scope_instance(&inner_scope)
        .unwrap();
    assert_eq!(outer_a_instance.scope_id(), outer_b_instance.scope_id());
    assert_ne!(outer_a_instance.id(), outer_b_instance.id());

    let root_wrapper = node(&document, "#root-wrapper");
    let root_shared = node(&document, "#root-shared");
    let outer_a = node(&document, "#outer-a");
    let outer_a_shared = node(&document, "#outer-a-shared");
    let outer_a_fallback = node(&document, "#outer-a-fallback");
    let inner = node(&document, "#inner");
    let inner_shared = node(&document, "#inner-shared");
    let outer_projected = node(&document, "#outer-projected");
    let root_projected = node(&document, "#root-projected");
    let outer_interactive = node(&document, "#outer-interactive");
    let outer_b = node(&document, "#outer-b");
    let outer_b_shared = node(&document, "#outer-b-shared");
    let outer_peer = node(&document, "#outer-peer");

    assign_scope(
        &mut document,
        &outer_a_instance,
        outer_a,
        &[
            outer_a,
            outer_a_shared,
            outer_a_fallback,
            outer_projected,
            outer_interactive,
        ],
    );
    assign_scope(
        &mut document,
        &outer_b_instance,
        outer_b,
        &[outer_b, outer_b_shared, outer_peer],
    );
    assign_scope(
        &mut document,
        &inner_instance,
        inner,
        &[inner, inner_shared],
    );

    document
        .set_node_selector_relations(root_wrapper, relations(None, None, None, Some(root_shared)))
        .unwrap();
    document
        .set_node_selector_relations(
            root_shared,
            relations(Some(root_wrapper), None, Some(root_projected), None),
        )
        .unwrap();
    document
        .set_node_selector_relations(
            root_projected,
            relations(Some(root_wrapper), Some(root_shared), None, None),
        )
        .unwrap();

    document
        .set_node_selector_relations(outer_a, relations(None, None, None, Some(outer_a_shared)))
        .unwrap();
    document
        .set_node_selector_relations(
            outer_a_shared,
            relations(Some(outer_a), None, Some(outer_a_fallback), None),
        )
        .unwrap();
    document
        .set_node_selector_relations(
            outer_a_fallback,
            relations(
                Some(outer_a),
                Some(outer_a_shared),
                Some(outer_projected),
                None,
            ),
        )
        .unwrap();
    document
        .set_node_selector_relations(
            outer_projected,
            relations(
                Some(outer_a),
                Some(outer_a_fallback),
                Some(outer_interactive),
                None,
            ),
        )
        .unwrap();
    document
        .set_node_selector_relations(
            outer_interactive,
            relations(Some(outer_a), Some(outer_projected), None, None),
        )
        .unwrap();

    document
        .set_node_selector_relations(inner, relations(None, None, None, Some(inner_shared)))
        .unwrap();
    document
        .set_node_selector_relations(inner_shared, relations(Some(inner), None, None, None))
        .unwrap();

    document
        .set_node_selector_relations(outer_b, relations(None, None, None, Some(outer_b_shared)))
        .unwrap();
    document
        .set_node_selector_relations(
            outer_b_shared,
            relations(Some(outer_b), None, Some(outer_peer), None),
        )
        .unwrap();
    document
        .set_node_selector_relations(
            outer_peer,
            relations(Some(outer_b), Some(outer_b_shared), None, None),
        )
        .unwrap();

    document.resolve_at_time_origin();
    let pixels = render(&mut document);
    assert_eq!(pixel_for(&document, &pixels, root_shared), [255, 0, 0, 255]);
    assert_eq!(
        pixel_for(&document, &pixels, root_projected),
        [255, 64, 64, 255]
    );
    assert_eq!(
        pixel_for(&document, &pixels, outer_a_shared),
        [0, 128, 255, 255]
    );
    assert_eq!(
        pixel_for(&document, &pixels, outer_a_fallback),
        [0, 64, 255, 255]
    );
    assert_eq!(
        pixel_for(&document, &pixels, outer_projected),
        [0, 192, 255, 255]
    );
    assert_eq!(
        pixel_for(&document, &pixels, inner_shared),
        [64, 255, 64, 255]
    );
    assert_eq!(
        pixel_for(&document, &pixels, outer_b_shared),
        [0, 128, 255, 255]
    );

    let (x, y) = center_for(&document, outer_interactive);
    assert!(document.set_hover_to(x, y));
    document.resolve_at_time_origin();
    let pixels = render(&mut document);
    assert_eq!(
        pixel_for(&document, &pixels, outer_interactive),
        [255, 128, 0, 255]
    );
    assert_eq!(pixel_for(&document, &pixels, outer_peer), [0, 0, 255, 255]);
    assert_eq!(
        pixel_for(&document, &pixels, inner_shared),
        [64, 255, 64, 255]
    );

    assert!(document.active_node());
    document.resolve_at_time_origin();
    let pixels = render(&mut document);
    assert_eq!(
        pixel_for(&document, &pixels, outer_interactive),
        [128, 0, 128, 255]
    );
    assert_eq!(pixel_for(&document, &pixels, outer_peer), [0, 0, 255, 255]);
}

#[test]
fn scoped_nodes_inherit_through_the_rendered_tree() {
    let mut document = document(
        r#"
        <style>
          html, body { margin: 0; }
          .root-ancestor { visibility: hidden; opacity: 0.25; }
          .root-ancestor .owned-target { background: rgb(255, 0, 0); }
        </style>
        <div class="root-ancestor">
          <section id="owned-root">
            <div id="owned-target" class="owned-target"></div>
          </section>
        </div>
        <section id="outer-root" style="visibility:hidden;opacity:0.25">
          <section id="inner-root">
            <div id="inner-target" class="owned-target"></div>
          </section>
        </section>
        <section id="callee-root" style="visibility:hidden;opacity:0.25">
          <div id="projected-root" class="owned-target"></div>
        </section>
        "#,
    );
    let blue = document
        .make_author_stylesheet(".owned-target { background: blue; } :root { opacity: 0.5; }");
    let green = document.make_author_stylesheet(".owned-target { background: green; }");
    let owned_scope = document.create_selector_scope([blue.clone()]).unwrap();
    let outer_scope = document.create_selector_scope([blue]).unwrap();
    let inner_scope = document.create_selector_scope([green]).unwrap();
    let owned_instance = document
        .create_selector_scope_instance(&owned_scope)
        .unwrap();
    let outer_instance = document
        .create_selector_scope_instance(&outer_scope)
        .unwrap();
    let inner_instance = document
        .create_selector_scope_instance(&inner_scope)
        .unwrap();
    let callee_instance = document
        .create_selector_scope_instance(&outer_scope)
        .unwrap();

    let owned_root = node(&document, "#owned-root");
    let owned_target = node(&document, "#owned-target");
    let outer_root = node(&document, "#outer-root");
    let inner_root = node(&document, "#inner-root");
    let inner_target = node(&document, "#inner-target");
    let callee_root = node(&document, "#callee-root");
    let projected_root = node(&document, "#projected-root");

    assign_scope(
        &mut document,
        &owned_instance,
        owned_root,
        &[owned_root, owned_target],
    );
    assign_scope(&mut document, &outer_instance, outer_root, &[outer_root]);
    assign_scope(
        &mut document,
        &inner_instance,
        inner_root,
        &[inner_root, inner_target],
    );
    assign_scope(&mut document, &callee_instance, callee_root, &[callee_root]);

    document.resolve_at_time_origin();

    assert_eq!(visibility(&document, owned_target), "Hidden");
    assert_eq!(visibility(&document, inner_target), "Hidden");
    assert_eq!(visibility(&document, projected_root), "Hidden");
    assert_eq!(opacity(&document, owned_root), 1.0);
    assert_eq!(opacity(&document, owned_target), 1.0);
    assert_eq!(opacity(&document, inner_target), 1.0);
    assert_eq!(opacity(&document, projected_root), 1.0);
}

#[test]
fn scope_identities_and_assignments_are_document_local_and_immutable() {
    let mut first = document("<div id='first'></div><span id='text'>text</span>");
    let mut second = document("<div id='second'></div>");
    let first_node = node(&first, "#first");
    let second_node = node(&second, "#second");
    let text_node = first.get_node(node(&first, "#text")).unwrap().children[0];

    let first_sheet = first.make_author_stylesheet(".shared { color: red; }");
    let second_sheet = second.make_author_stylesheet(".shared { color: blue; }");
    let first_scope = first.create_selector_scope([first_sheet]).unwrap();
    let second_scope = second.create_selector_scope([second_sheet]).unwrap();
    let first_instance = first.create_selector_scope_instance(&first_scope).unwrap();
    let first_other_instance = first.create_selector_scope_instance(&first_scope).unwrap();
    let second_instance = second
        .create_selector_scope_instance(&second_scope)
        .unwrap();

    assert_ne!(
        first_scope.id().document_id(),
        second_scope.id().document_id()
    );
    assert_eq!(
        first
            .set_node_selector_scope(first_node, first_node, &second_instance)
            .unwrap_err(),
        SelectorScopeError::ForeignScope
    );
    assert_eq!(
        first
            .set_node_selector_scope(text_node, first_node, &first_instance)
            .unwrap_err(),
        SelectorScopeError::NonElementNode(text_node)
    );
    first
        .set_node_selector_scope(first_node, first_node, &first_instance)
        .unwrap();
    assert_eq!(
        first
            .set_node_selector_scope(first_node, first_node, &first_other_instance)
            .unwrap_err(),
        SelectorScopeError::ScopeMembershipConflict(first_node)
    );
    first
        .set_node_selector_relations(first_node, relations(None, None, None, None))
        .unwrap();
    assert_eq!(
        first
            .set_node_selector_relations(first_node, relations(Some(first_node), None, None, None),)
            .unwrap_err(),
        SelectorScopeError::SelectorRelationsConflict(first_node)
    );
    assert_ne!(
        first_instance.id().document_id(),
        second_instance.id().document_id()
    );
    assert_eq!(second_instance.id().serial(), 1);
    assert_eq!(second_node, node(&second, "#second"));
}

#[test]
fn fresh_members_share_responsive_rules_but_not_retired_relationships() {
    use blitz_dom::{QualName, ns};
    let mut doc = document("<main><div id='a'></div><div id='b'></div></main>");
    let parent = node(&doc, "main");
    let a = node(&doc, "#a");
    let b = node(&doc, "#b");
    let sheet = doc.make_author_stylesheet(
        "div { width:20px; height:20px } div + div {opacity:0.25}
         @media(max-width:350px) {div {width:40px}}",
    );
    let def = doc.create_selector_scope([sheet]).unwrap();
    let instance = doc.create_selector_scope_instance(&def).unwrap();
    assign_scope(&mut doc, &instance, b, &[a, b]);
    doc.set_node_selector_relations(b, relations(None, Some(a), None, None))
        .unwrap();
    doc.resolve_at_time_origin();
    assert_eq!(opacity(&doc, b), 0.25);
    assert_eq!(doc.get_node(b).unwrap().final_layout().size.width, 20.0);

    let replacement = {
        let mut m = doc.mutate();
        m.remove_and_drop_node(a);
        let id = m.create_element(QualName::new(None, ns!(html), "div".into()), vec![]);
        m.append_children(parent, &[id]);
        id
    };
    // Verify the fixture did reuse the slot, without using the slot as an identity.
    assert_eq!(replacement.as_u64() as u32, a.as_u64() as u32);
    assert_ne!(replacement, a);
    assert!(
        matches!(doc.set_node_selector_scope(a,b,&instance), Err(SelectorScopeError::MissingNode(id)) if id == a)
    );
    assign_scope(&mut doc, &instance, b, &[replacement]);
    doc.viewport_mut().window_size = (300, HEIGHT);
    doc.resolve_at_time_origin();
    assert_eq!(opacity(&doc, b), 1.0);
    for id in [b, replacement] {
        assert_eq!(doc.get_node(id).unwrap().final_layout().size.width, 40.0);
    }
}
