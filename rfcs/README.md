# rfcs

One record per non-trivial change. Copy [`0000-template.md`](0000-template.md),
take the next number, and open the RFC as the first commit of the feature
branch, so review of the design and of the code happen in the same PR.

Statuses: `DRAFT` → `PLANNED` → `IMPLEMENTED`, or `REJECTED` / `DEPRECATED`.
The status lives in the RFC's header table and in the index below.

[RFC 0001](0001-roadmap.md) is the roadmap: it orders the others and explains
the stacked-branch workflow.

| RFC  | Title                                   | Branch                    | Status  |
| ---- | --------------------------------------- | ------------------------- | ------- |
| 0001 | [Roadmap](0001-roadmap.md)              | `rfc/roadmap`             | DRAFT   |
| 0002 | [Mutable images](0002-mutable-images.md) | `feat/image-mutable`     | IMPLEMENTED |
| 0003 | [Image loading](0003-image-loading.md)  | `feat/image-loader`       | PLANNED |
| 0004 | [Web platform crate](0004-web-platform.md) | `feat/web-platform`    | PLANNED |
| 0005 | [Video](0005-video.md)                  | `feat/video`              | IMPLEMENTED |
| 0006 | [Semantic tree](0006-semantic-tree.md)  | `feat/semantics`          | PLANNED |
| 0007 | [Keyboard navigation](0007-keyboard-navigation.md) | `feat/focus-navigation` | PLANNED |
| 0008 | [Text editing](0008-text-editing.md)    | `feat/text-editing`       | PLANNED |
| 0009 | [AccessKit on native](0009-accesskit-native.md) | `feat/accesskit`  | PLANNED |
| 0010 | [Web accessibility](0010-web-accessibility.md) | `feat/web-a11y`    | PLANNED |
| 0011 | [Zoom and text scale](0011-zoom-and-text-scale.md) | `feat/zoom`    | PLANNED |
| 0012 | [Platform targets](0012-platform-targets.md) | `feat/platform-targets` | PLANNED |
| 0013 | [System preferences](0013-system-preferences.md) | `feat/system-preferences` | PLANNED |
| 0014 | [Font fallback](0014-font-fallback.md)  | `feat/font-fallback`      | PLANNED |
| 0015 | [wgpu `render_into`](0015-wgpu-render-into.md) | `feat/wgpu-render-into` | IMPLEMENTED |
| 0016 | [Nix test apps](0016-nix-test-apps.md) | `feat/nix-test-apps`      | PLANNED |
| 0017 | [Web forms](0017-web-forms.md)          | `feat/shadcn-support`    | PLANNED |
| 0018 | [Pinch and wheel zoom](0018-pinch-zoom.md) | `feat/shadcn-support`    | PLANNED |

Links to 0002–0018 resolve once each branch is merged.
