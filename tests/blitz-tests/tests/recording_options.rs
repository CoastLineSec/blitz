use anyrender::{Scene, recording::RenderCommand};
use blitz_dom::{Attribute, BaseDocument, DocumentConfig, qual_name};
use blitz_paint::{PaintOptions, paint_scene, paint_scene_with_options};
use blitz_traits::shell::{ColorScheme, Viewport};

fn document(ancestor_style: &str, subject_style: &str) -> BaseDocument {
    let mut doc = BaseDocument::new(DocumentConfig {
        viewport: Some(Viewport::new(100, 100, 1.0, ColorScheme::Light)),
        ..DocumentConfig::default()
    });
    let root = doc.root_node().id;
    {
        let mut dom = doc.mutate();
        let html = dom.create_element(qual_name!("html", html), Vec::new());
        let body = dom.create_element(
            qual_name!("body", html),
            vec![Attribute {
                name: qual_name!("style"),
                value: "margin:0;width:100px;height:100px".into(),
            }],
        );
        let ancestor = dom.create_element(
            qual_name!("div", html),
            vec![Attribute {
                name: qual_name!("style"),
                value: ancestor_style.into(),
            }],
        );
        let subject = dom.create_element(
            qual_name!("div", html),
            vec![Attribute {
                name: qual_name!("style"),
                value: subject_style.into(),
            }],
        );
        dom.append_children(root, &[html]);
        dom.append_children(html, &[body]);
        dom.append_children(body, &[ancestor]);
        dom.append_children(ancestor, &[subject]);
    }
    doc.resolve_at_time_origin();
    doc
}

fn record(doc: &mut BaseDocument, disable_culling: bool) -> Scene {
    let mut scene = Scene::new();
    paint_scene_with_options(
        &mut scene,
        doc,
        1.0,
        100,
        100,
        0,
        0,
        PaintOptions { disable_culling },
    );
    scene
}

fn filter_count(scene: &Scene) -> usize {
    scene
        .commands
        .iter()
        .filter(
            |command| matches!(command, RenderCommand::PushLayer(layer) if layer.filter.is_some()),
        )
        .count()
}

#[test]
fn ordinary_entry_point_matches_default_options() {
    let mut doc = document(
        "position:relative;width:70px;height:70px;overflow:hidden;border-radius:8px",
        "width:30px;height:30px;filter:blur(2px);opacity:0.5;transform:translate(4px,5px);background:red;clip-path:circle(40%)",
    );
    let mut ordinary = Scene::new();
    paint_scene(&mut ordinary, &mut doc, 1.0, 100, 100, 0, 0);
    assert_eq!(ordinary, record(&mut doc, false));
    // In-view layer, opacity, transform, and authored clipping commands do
    // not change just because geometric traversal culling is disabled.
    assert_eq!(ordinary, record(&mut doc, true));
    assert_eq!(filter_count(&ordinary), 1);
}

#[test]
fn opt_in_records_filter_source_outside_viewport() {
    let mut doc = document(
        "position:relative;width:100px;height:100px",
        "position:absolute;left:150px;top:10px;width:10px;height:10px;filter:blur(20px);background:red",
    );
    assert_eq!(filter_count(&record(&mut doc, false)), 0);
    assert_eq!(filter_count(&record(&mut doc, true)), 1);
}

#[test]
fn opt_in_records_filter_source_outside_ancestor_scrollport() {
    let mut doc = document(
        "position:relative;width:20px;height:20px;overflow:hidden",
        "position:absolute;left:40px;top:0;width:10px;height:10px;filter:blur(20px);background:red",
    );
    let ordinary = record(&mut doc, false);
    let complete = record(&mut doc, true);
    assert_eq!(filter_count(&ordinary), 0);
    assert_eq!(filter_count(&complete), 1);
    assert!(
        complete
            .commands
            .iter()
            .any(|command| { matches!(command, RenderCommand::PushClipLayer(_)) })
    );
}

#[test]
fn opt_in_retains_offscreen_child_in_ancestor_filter_source() {
    let mut doc = document(
        "position:relative;width:100px;height:100px;filter:blur(20px)",
        "position:absolute;left:150px;top:10px;width:10px;height:10px;background:red",
    );
    let ordinary = record(&mut doc, false);
    let complete = record(&mut doc, true);
    assert_eq!(filter_count(&ordinary), 1);
    assert_eq!(filter_count(&complete), 1);
    let fills = |scene: &Scene| {
        scene
            .commands
            .iter()
            .filter(|command| matches!(command, RenderCommand::Fill(_)))
            .count()
    };
    assert_eq!(fills(&complete), fills(&ordinary) + 1);
}

#[test]
fn opt_in_preserves_semantic_no_paint_ancestry() {
    for hidden in ["display:none", "visibility:hidden", "opacity:0"] {
        let mut doc = document(
            &format!("width:100px;height:100px;{hidden}"),
            "width:10px;height:10px;visibility:visible;filter:blur(2px);background:red",
        );
        assert_eq!(filter_count(&record(&mut doc, false)), 0, "{hidden}");
        assert_eq!(filter_count(&record(&mut doc, true)), 0, "{hidden}");
    }
}

#[cfg(feature = "legacy-hidden-filter-hoisting")]
#[test]
fn raised_visible_children_cross_hidden_filters_but_not_overflow_clips() {
    use anyrender::render_to_buffer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;
    use blitz_html::HtmlDocument;

    // Each wrapper is the sole clip in turn. The red box spans x=8..28.
    for wrapper in ["outer", "hidden", "inner"] {
        for width in [5, 18, 60] {
            let html = format!(
                r#"<!doctype html><style>
                body {{ margin:0 }}
                div {{ position:relative; width:60px; height:40px }}
                #hidden {{ visibility:hidden; filter:brightness(.5); background:blue }}
                #inner {{ visibility:visible; filter:grayscale(.4) }}
                #{wrapper} {{ overflow:clip; width:{width}px }}
                #raised, #sibling {{ position:absolute; z-index:1; top:8px; left:8px;
                  width:20px; height:20px; background:red; visibility:visible }}
                #sibling {{ visibility:hidden; left:32px }}
                </style><div id="outer"><div id="hidden"><div id="inner">
                <div id="raised"></div><div id="sibling"></div>
                </div></div></div>"#
            );
            let mut doc = HtmlDocument::from_html(
                &html,
                DocumentConfig {
                    viewport: Some(Viewport::new(80, 40, 1.0, ColorScheme::Light)),
                    ..Default::default()
                },
            );
            doc.resolve_at_time_origin();
            let subject = doc.query_selector("#raised").unwrap().unwrap();
            let pixels = render_to_buffer::<VelloCpuImageRenderer, _>(
                |scene| paint_scene(scene, &mut doc, 1., 80, 40, 0, 0),
                80,
                40,
            );
            for x in [4, 14, 22, 40] {
                let expected = (8..28).contains(&x) && x < width;
                assert_eq!(
                    pixels[(14 * 80 + x) * 4 + 3] != 0,
                    expected,
                    "{wrapper} {width} {x}"
                );
                assert_eq!(
                    doc.hit(x as f32, 14.)
                        .is_some_and(|hit| hit.node_id == subject),
                    expected,
                    "{wrapper} {width} {x}"
                );
            }
            if wrapper == "inner" && width == 18 {
                let inner = doc.query_selector("#inner").unwrap().unwrap();
                for (filter, visible) in [("opacity(0)", false), ("grayscale(.4)", true)] {
                    doc.set_style_property(inner, "filter", filter);
                    doc.resolve_at_time_origin();
                    let pixels = render_to_buffer::<VelloCpuImageRenderer, _>(
                        |scene| paint_scene(scene, &mut doc, 1., 80, 40, 0, 0),
                        80,
                        40,
                    );
                    assert_eq!(pixels[(14 * 80 + 14) * 4 + 3] != 0, visible, "{filter}");
                    assert_eq!(
                        doc.hit(14., 14.).is_some_and(|hit| hit.node_id == subject),
                        visible,
                        "{filter}"
                    );
                }
            }
        }
    }
}
