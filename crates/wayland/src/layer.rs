use config::model::HudAnchor;
use pressflow_core::SurfacePlacement;
use smithay_client_toolkit::shell::wlr_layer::Anchor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerPlacement {
    pub anchor: Anchor,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub left: i32,
}

#[must_use]
pub fn map_placement(placement: SurfacePlacement) -> LayerPlacement {
    let m = i32::try_from(placement.margin).unwrap_or(i32::MAX);
    match placement.anchor {
        HudAnchor::Top => LayerPlacement {
            anchor: Anchor::TOP,
            top: m,
            right: 0,
            bottom: 0,
            left: 0,
        },
        HudAnchor::Bottom => LayerPlacement {
            anchor: Anchor::BOTTOM,
            top: 0,
            right: 0,
            bottom: m,
            left: 0,
        },
        HudAnchor::Left => LayerPlacement {
            anchor: Anchor::LEFT,
            top: 0,
            right: 0,
            bottom: 0,
            left: m,
        },
        HudAnchor::Right => LayerPlacement {
            anchor: Anchor::RIGHT,
            top: 0,
            right: m,
            bottom: 0,
            left: 0,
        },
        HudAnchor::Center => LayerPlacement {
            anchor: Anchor::empty(),
            top: 0,
            right: 0,
            bottom: 0,
            left: 0,
        },
        HudAnchor::TopLeft => LayerPlacement {
            anchor: Anchor::TOP | Anchor::LEFT,
            top: m,
            right: 0,
            bottom: 0,
            left: m,
        },
        HudAnchor::TopRight => LayerPlacement {
            anchor: Anchor::TOP | Anchor::RIGHT,
            top: m,
            right: m,
            bottom: 0,
            left: 0,
        },
        HudAnchor::BottomLeft => LayerPlacement {
            anchor: Anchor::BOTTOM | Anchor::LEFT,
            top: 0,
            right: 0,
            bottom: m,
            left: m,
        },
        HudAnchor::BottomRight => LayerPlacement {
            anchor: Anchor::BOTTOM | Anchor::RIGHT,
            top: 0,
            right: m,
            bottom: m,
            left: 0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_nine_anchors_and_margins() {
        let p = |anchor| {
            map_placement(SurfacePlacement {
                anchor,
                margin: 16,
            })
        };

        let expected = |anchor, top, right, bottom, left| LayerPlacement {
            anchor,
            top,
            right,
            bottom,
            left,
        };

        assert_eq!(p(HudAnchor::Top), expected(Anchor::TOP, 16, 0, 0, 0));
        assert_eq!(p(HudAnchor::Bottom), expected(Anchor::BOTTOM, 0, 0, 16, 0));
        assert_eq!(p(HudAnchor::Left), expected(Anchor::LEFT, 0, 0, 0, 16));
        assert_eq!(p(HudAnchor::Right), expected(Anchor::RIGHT, 0, 16, 0, 0));
        assert_eq!(p(HudAnchor::Center), expected(Anchor::empty(), 0, 0, 0, 0));
        assert_eq!(
            p(HudAnchor::TopLeft),
            expected(Anchor::TOP | Anchor::LEFT, 16, 0, 0, 16)
        );
        assert_eq!(
            p(HudAnchor::TopRight),
            expected(Anchor::TOP | Anchor::RIGHT, 16, 16, 0, 0)
        );
        assert_eq!(
            p(HudAnchor::BottomLeft),
            expected(Anchor::BOTTOM | Anchor::LEFT, 0, 0, 16, 16)
        );
        assert_eq!(
            p(HudAnchor::BottomRight),
            expected(Anchor::BOTTOM | Anchor::RIGHT, 0, 16, 16, 0)
        );
    }
}
