//! 视图缩放档位：从 0.85 起每档 +0.15，共 5 档线性缩放，默认 1.0（对应 TS 的 panes/view-scale.ts）。

pub const VIEW_SCALES: [f64; 5] = [0.85, 1.0, 1.15, 1.3, 1.45];
/// 默认档位为 1.0（第二档），比最小档大一级。
pub const DEFAULT_VIEW_SCALE_INDEX: i32 = 1;

pub fn clamp_view_scale_index(index: i32) -> usize {
    (VIEW_SCALES.len() as i32 - 1).min(0.max(index)) as usize
}

pub fn adjust_view_scale_index(index: i32, direction: i32) -> i32 {
    clamp_view_scale_index(index + direction.signum()) as i32
}

pub fn view_scale_at(index: i32) -> f64 {
    VIEW_SCALES[clamp_view_scale_index(index)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_scales_five_linear_steps_default_one() {
        assert_eq!(VIEW_SCALES.len(), 5);
        assert_eq!(VIEW_SCALES, [0.85, 1.0, 1.15, 1.3, 1.45]);
        let step = VIEW_SCALES[1] - VIEW_SCALES[0];
        for i in 2..VIEW_SCALES.len() {
            assert!((VIEW_SCALES[i] - VIEW_SCALES[i - 1] - step).abs() < 1e-9);
        }
        assert_eq!(DEFAULT_VIEW_SCALE_INDEX, 1);
        assert_eq!(view_scale_at(DEFAULT_VIEW_SCALE_INDEX), 1.0);
        assert_eq!(view_scale_at(DEFAULT_VIEW_SCALE_INDEX - 1), 0.85);
    }

    #[test]
    fn view_scale_adjust_and_clamp() {
        assert_eq!(adjust_view_scale_index(1, 1), 2);
        assert_eq!(adjust_view_scale_index(1, -1), 0);
        assert_eq!(adjust_view_scale_index(4, 1), 4);
        assert_eq!(adjust_view_scale_index(0, -1), 0);
        assert_eq!(clamp_view_scale_index(99), 4);
        assert_eq!(clamp_view_scale_index(-3), 0);
        assert_eq!(view_scale_at(99), 1.45);
    }
}
