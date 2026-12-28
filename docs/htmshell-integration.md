# HTMShell integration patch register

This branch maintains Blitz on the [selector-scope base][scope], whose parent
is [DioxusLabs/blitz 389e3762][base]. It is not a merge of a newer engine.
All engine files below are relative to `packages/`. The linked HTMShell
commits identify the source of each port. Run the engine regressions with
`cargo test --locked -p blitz-dom -p blitz-html -p blitz-paint -p blitz-traits`.
Consumer tests refer to [HTMShell at the responsive styling revision][media].

## DOM and selectors

- **Selector ownership** — inherited from [the base][scope]. In
  `blitz-dom/src/{lib.rs,document.rs,node/node.rs,stylo.rs}`, selectors see
  the owning template and its projected children follow caller ownership.
  Inheritance still follows layout ancestry. See `blitz-html/tests/selector_scope.rs`.
  [#889](https://github.com/DioxusLabs/blitz/issues/889) and
  [#892](https://github.com/DioxusLabs/blitz/pull/892) discuss related isolation.
  Require equivalent instance, sibling, projection and inheritance behavior
  without extra layout boxes before replacing this model.
- **Root and responsive rules** — [integration][dom], from [root][root] and
  [media][media]. In `blitz-dom/src/stylo.rs`, a missing selector parent is
  not evidence of a document root. In `blitz-dom/src/document.rs`, recheck
  scoped media conditions when the device changes, including before first
  layout. Refresh shared definitions without reparsing or keeping stale
  instance cascades. Run `scoped_nodes_inherit_through_the_rendered_tree`,
  `blitz-html/tests/responsive_scope.rs` and the consumer tests
  `component_styles` and `component_repeat_rows`. A replacement must cover
  new and existing instances, independent viewports and scoped-only rules.
  Shadow DOM work alone does not establish equivalence.
- **Inline hits** — [integration][hits], from [inline coordinates][inline].
  In `blitz-dom/src/node/node.rs`, test inline children before subtracting
  padding. [#850](https://github.com/DioxusLabs/blitz/pull/850) concerns
  that arithmetic. Separately, bound exact text hits to the measured line
  and keep `hit_inline_text` glyph-only so callers need not revisit
  ineligible children. Run HTMShell's `inline_pointer` suite. Retire these
  separately only with padded child, empty block space, measured boundary
  and clipped child coverage; nearest-cluster selection is not exact hit testing.

## Paint and form controls

- **Range controls** — [integration][range-port], from [range][range].
  `blitz-dom/assets/default.css` and `blitz-paint/src/render/form_controls.rs`
  provide dimensions, track, fill and thumb only for marked inputs.
  An unknown reading is not zero. [#487](https://github.com/DioxusLabs/blitz/pull/487)
  is related, not a drop-in replacement. Require matching disabled and
  missing-value states, scale, endpoints, transforms and damage; check
  `range_paint` and `hardware_range_thumb_moves_with_authoritative_volume`.
- **Scrolled inline content and empty clips** — [integration][geometry].
  [Inline scroll][scroll] uses the content transform once in
  `blitz-paint/src/render.rs` (see [#2035](https://github.com/DioxusLabs/blitz/pull/2035)).
  Verify `inline_content_moves_once_by_the_logical_delta` and stationary
  viewport clips. This is not a change to transformed hit testing.
  [Empty insets][clip] in `blitz-paint/src/render/clip_path.rs` keep an
  empty path instead of dropping the clip. See [#1662](https://github.com/DioxusLabs/blitz/pull/1662)
  and [#2052](https://github.com/DioxusLabs/blitz/pull/2052). Require
  `collapsed_insets_expose_the_lower_control_for_paint_and_hits` and
  `hardware_empty_inset_clips_hide_and_restore_paint` before retiring.
- **Complete filter inputs** — [integration][options], from [recording][filter].
  `blitz-paint/src/{lib.rs,render.rs}` allow complete SourceGraphic recording
  without changing the ordinary painter. No equivalent upstream change
  established. Run `recording_options_tests` and the consumer's
  `hardware_offscreen_filter_inputs_match_padded_viewport_crop`.
  Require nested filters, offscreen descendants, authored clips and
  default-path equivalence before removal.

The consumer owns interaction policy, stationary-pointer reconciliation,
authorization, presentation and recording budgets. Vello Encoding and
libspa-sys overrides are independent. Keep workspace manifests and licenses
intact. A newer upstream implementation is not sufficient evidence to retire
a patch without running its engine and consumer checks.

[scope]: https://github.com/CoastLineSec/blitz/commit/74b51b07ac0562b8de7a52bc6c1ba4511706af93
[base]: https://github.com/DioxusLabs/blitz/commit/389e3762fc0ac19f6de7c0cec7201d0c8bde393a
[dom]: https://github.com/CoastLineSec/blitz/commit/97c800e61b46f154d0ecc6e9990e949454d268d2
[hits]: https://github.com/CoastLineSec/blitz/commit/a683deddeb00f3252a8ba8e5c6b592946dc8c035
[range-port]: https://github.com/CoastLineSec/blitz/commit/2b1f468d0f655f704024a65e2873cb582ed85fab
[geometry]: https://github.com/CoastLineSec/blitz/commit/09138400730bc647fb45f21413b8a8f503f80f8b
[options]: https://github.com/CoastLineSec/blitz/commit/f5927979c9c38b37c90b56b89e6310783dfd320c
[root]: https://github.com/CoastLineSec/HTMShell/commit/61f660476b798a3ca97b423fd10d03e017ef1ea8
[media]: https://github.com/CoastLineSec/HTMShell/commit/ced2f9a68decec0b5c1c8efc980f1e45561957a4
[inline]: https://github.com/CoastLineSec/HTMShell/commit/9e7189e0c82c492840d2d7de00a112e4f60d1078
[range]: https://github.com/CoastLineSec/HTMShell/commit/ecea068d11603330e894667156ab4ef8c3020bbe
[scroll]: https://github.com/CoastLineSec/HTMShell/commit/617c9d185c61908e23a25a06cd812f425ec0d99d
[clip]: https://github.com/CoastLineSec/HTMShell/commit/85a49929c3553a9fad99676e58fd5d751deaa916
[filter]: https://github.com/CoastLineSec/HTMShell/commit/749a84162e7939bffd5ad93ce232abb1814c5ae8
