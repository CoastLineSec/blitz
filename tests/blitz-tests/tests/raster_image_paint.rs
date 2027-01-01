use std::sync::Arc;

use anyrender::render_to_buffer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::node::{ImageData, RasterImageData, SpecialElementData, SvgImageData};
use blitz_paint::paint_scene;
use blitz_test_harness::{Harness, HarnessOptions};

fn paint_raster_image(style: &str, scale: f32) -> Vec<u8> {
    paint_image(
        style,
        scale,
        ImageData::Raster(RasterImageData::new(1, 1, Arc::new(vec![0, 0, 255, 255]))),
    )
}

fn paint_image(style: &str, scale: f32, data: ImageData) -> Vec<u8> {
    let mut harness = Harness::from_html_with(
        &format!(
            r#"<body style="margin:0;background:white">
                <img id="image" style="display:block;background:red;{style}">
            </body>"#
        ),
        HarnessOptions {
            width: 32,
            height: 32,
            scale,
            ..Default::default()
        },
    );
    let image = harness.node("#image");
    harness
        .base_mut()
        .get_node_mut(image)
        .unwrap()
        .element_data_mut()
        .unwrap()
        .special_data = SpecialElementData::Image(Box::new(data));

    render_to_buffer::<VelloCpuImageRenderer, _>(
        |scene| paint_scene(scene, &mut harness.base_mut(), 1.0, 32, 32, 0, 0),
        32,
        32,
    )
}

#[test]
fn rounded_replaced_content_is_clipped_once_with_or_without_overflow() {
    let svg = SvgImageData::from_data(
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><rect y="-10" width="40" height="40" fill="blue"/></svg>"#,
        &usvg::Options::default(),
        &usvg::Resolvers::default(),
    )
    .unwrap();
    for scale in [1.0, 1.25] {
        let css = "width:16px;height:16px;border-radius:50%;padding:4px;object-fit:cover;object-position:75% 50%";
        let image = || ImageData::Svg(svg.clone());
        let pixels = paint_image(css, scale, image());
        assert_eq!(
            pixels,
            paint_image(&format!("{css};overflow:hidden"), scale, image()),
            "the curved edge must not be anti-aliased twice"
        );
        for buffer in [&pixels, &paint_raster_image(css, scale)] {
            let rgb = |p: usize| &buffer[(p * 33) * 4..][..3];
            assert_eq!(rgb((4.0 * scale) as usize), [255, 0, 0], "padding");
            assert_eq!(rgb((12.0 * scale) as usize), [0, 0, 255], "image");
            assert_eq!(rgb(31), [255; 3], "outside");
        }
        // The SVG extends outside its own viewport. Even inside the curved
        // content edge the letterbox must show the image's red background.
        let contained = paint_image(&format!("{css};object-fit:contain"), scale, image());
        let at = ((6.0 * scale) as usize * 32 + (12.0 * scale) as usize) * 4;
        assert_eq!(&contained[at..at + 3], &[255, 0, 0]);
    }
}

#[test]
fn raster_image_fills_content_box_at_fractional_scale() {
    let pixels = paint_raster_image("width:20.8px;height:20.8px", 1.25);
    for y in 0..26 {
        for x in 0..26 {
            let i = (y * 32 + x) * 4;
            assert_eq!(&pixels[i..i + 4], &[0, 0, 255, 255], "pixel ({x}, {y})");
        }
    }
}

#[test]
fn raster_image_does_not_paint_when_snapped_insets_exceed_the_box() {
    let pixels = paint_raster_image(
        "width:0;height:12px;border:.5px solid transparent;padding:0 .07px 0 .25px",
        2.0,
    );
    assert!(
        !pixels
            .chunks_exact(4)
            .any(|pixel| pixel == [0, 0, 255, 255])
    );
}
