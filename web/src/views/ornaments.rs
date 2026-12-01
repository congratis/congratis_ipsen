//! Раскладка игрушек на ёлке.
//!
//! `ornament_positions` отдаёт координаты в процентах кадра 3:2 (текущая сцена).
//! `ornament_positions_in_image` пересчитывает их в проценты самой картинки: так
//! считает сцена макета (`object-fit: cover` без JS, B2.2).

/// Соотношение сторон картинки сцены (2752×1536).
pub(crate) const IMAGE_ASPECT: f64 = 2752.0 / 1536.0;
/// Соотношение сторон кадра, в котором заданы исходные координаты.
const FRAME_ASPECT: f64 = 1.5;
/// Коэффициент пересчёта по горизонтали: кадр уже картинки, K ≈ 0.837.
pub(crate) const FRAME_TO_IMAGE_X: f64 = FRAME_ASPECT / IMAGE_ASPECT;

/// Координаты из «% кадра 3:2» в «% картинки»: `x' = 50 + (x − 50)·K`, `y` не меняется.
pub(crate) fn frame_to_image(point: (f64, f64)) -> (f64, f64) {
    (50.0 + (point.0 - 50.0) * FRAME_TO_IMAGE_X, point.1)
}

pub(crate) fn ornament_positions_in_image(count: usize) -> Vec<(f64, f64)> {
    ornament_positions(count)
        .into_iter()
        .map(frame_to_image)
        .collect()
}

pub(crate) fn ornament_positions(count: usize) -> Vec<(f64, f64)> {
    const DEFAULT: [(f64, f64); 20] = [
        (50.2, 18.3),
        (46.2, 27.9),
        (55.1, 28.7),
        (41.5, 38.1),
        (50.5, 38.5),
        (59.1, 38.6),
        (37.7, 49.8),
        (46.5, 50.3),
        (55.2, 50.5),
        (63.8, 50.7),
        (35.9, 60.4),
        (45.0, 61.0),
        (55.3, 61.1),
        (64.5, 61.6),
        (32.3, 72.5),
        (42.7, 73.2),
        (56.0, 73.6),
        (66.0, 73.3),
        (45.4, 85.2),
        (59.7, 85.5),
    ];
    if count == 20 {
        return DEFAULT.to_vec();
    }
    let row_capacity = [1usize, 2, 3, 4, 5, 6, 7, 7];
    let row_y = [17.5, 27.0, 36.5, 46.0, 55.5, 65.0, 74.5, 84.0];
    let mut remaining = count.min(congratis_domain::MAX_CAMPAIGN_PARTICIPANTS as usize);
    let mut points = Vec::with_capacity(remaining);
    for (row, capacity) in row_capacity.iter().enumerate() {
        if remaining == 0 {
            break;
        }
        let columns = remaining.min(*capacity);
        let half_span = if columns <= 1 {
            0.0
        } else {
            5.0 + row as f64 * 1.9
        };
        for column in 0..columns {
            let offset = if columns <= 1 {
                0.0
            } else {
                (column as f64 / (columns - 1) as f64) * 2.0 - 1.0
            };
            points.push((50.0 + offset * half_span, row_y[row]));
        }
        remaining -= columns;
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_matches_count_up_to_35() {
        for count in 0..=congratis_domain::MAX_CAMPAIGN_PARTICIPANTS as usize {
            assert_eq!(ornament_positions(count).len(), count, "count={count}");
            assert_eq!(
                ornament_positions_in_image(count).len(),
                count,
                "count={count}"
            );
        }
    }

    #[test]
    fn count_above_35_is_capped() {
        assert_eq!(
            ornament_positions(50).len(),
            congratis_domain::MAX_CAMPAIGN_PARTICIPANTS as usize
        );
    }

    #[test]
    fn coordinates_stay_inside_bounds() {
        for count in 0..=35 {
            for (x, y) in ornament_positions(count)
                .into_iter()
                .chain(ornament_positions_in_image(count))
            {
                assert!((0.0..=100.0).contains(&x), "x={x} count={count}");
                assert!((0.0..=100.0).contains(&y), "y={y} count={count}");
            }
        }
    }

    #[test]
    fn layout_is_deterministic() {
        assert_eq!(ornament_positions(13), ornament_positions(13));
    }

    #[test]
    fn factor_is_about_0_837() {
        assert!((FRAME_TO_IMAGE_X - 0.837).abs() < 0.001);
    }

    #[test]
    fn conversion_keeps_center_and_y_and_narrows_x() {
        assert_eq!(frame_to_image((50.0, 40.0)), (50.0, 40.0));
        let (x, y) = frame_to_image((70.0, 33.0));
        assert_eq!(y, 33.0);
        assert!((x - (50.0 + 20.0 * FRAME_TO_IMAGE_X)).abs() < 1e-9);
        assert!(x < 70.0);
    }
}
