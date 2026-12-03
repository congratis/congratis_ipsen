//! Раскладка игрушек на ёлке.
//!
//! `ornament_positions` отдаёт координаты в процентах кадра 3:2 (текущая сцена),
//! рассчитанные ровными рядами по силуэту ёлки.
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

/// Ось ёлки на картинке, % ширины.
const AXIS_X: f64 = 51.7;
/// Зона шаров по высоте картинки: от верхушки до нижних лап, % высоты.
const Y_TOP: f64 = 14.0;
const Y_BOTTOM: f64 = 61.5;
/// Максимальные интервалы между рядами и шарами в ряду.
const MAX_ROW_GAP: f64 = 9.5;
const MAX_COLUMN_GAP: f64 = 5.0;

/// Полуширина ёлки на высоте `y` (% ширины картинки); приближение по фото сцены.
fn tree_half_width(y: f64) -> f64 {
    3.2 + (y - 12.0) * 0.186
}

/// Число шаров в каждом ряду: треугольник 1, 2, 3, …; лишнее снимается снизу вверх.
fn row_counts(count: usize) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    let mut rows = 1usize;
    while rows * (rows + 1) / 2 < count {
        rows += 1;
    }
    let mut counts: Vec<usize> = (1..=rows).collect();
    let mut excess = counts.iter().sum::<usize>() - count;
    let mut row = rows - 1;
    while excess > 0 {
        counts[row] -= 1;
        excess -= 1;
        row = if row == 0 { rows - 1 } else { row - 1 };
    }
    counts.retain(|columns| *columns > 0);
    counts
}

/// Ровная раскладка по силуэту ёлки в процентах картинки: ряды с одинаковым
/// шагом по вертикали, в рядах одинаковый шаг по горизонтали, ось симметрии одна.
fn tree_layout_in_image(count: usize) -> Vec<(f64, f64)> {
    let count = count.min(congratis_domain::MAX_CAMPAIGN_PARTICIPANTS as usize);
    let counts = row_counts(count);
    let rows = counts.len();
    if rows == 0 {
        return Vec::new();
    }
    let band = Y_BOTTOM - Y_TOP;
    let row_gap = if rows > 1 {
        MAX_ROW_GAP.min(band / (rows - 1) as f64)
    } else {
        0.0
    };
    let first_y = Y_TOP + (band - row_gap * (rows - 1) as f64) / 2.0;
    let ys: Vec<f64> = (0..rows)
        .map(|row| first_y + row_gap * row as f64)
        .collect();
    let mut step = MAX_COLUMN_GAP;
    for (columns, y) in counts.iter().zip(&ys) {
        if *columns > 1 {
            step = step.min(1.7 * tree_half_width(*y) / (*columns - 1) as f64);
        }
    }
    let mut points = Vec::with_capacity(count);
    for (columns, y) in counts.iter().zip(&ys) {
        for column in 0..*columns {
            let offset = column as f64 - (*columns as f64 - 1.0) / 2.0;
            points.push((AXIS_X + offset * step, *y));
        }
    }
    points
}

pub(crate) fn ornament_positions_in_image(count: usize) -> Vec<(f64, f64)> {
    ornament_positions(count)
        .into_iter()
        .map(frame_to_image)
        .collect()
}

/// Те же точки в «% кадра 3:2» (обратный пересчёт `frame_to_image`).
pub(crate) fn ornament_positions(count: usize) -> Vec<(f64, f64)> {
    tree_layout_in_image(count)
        .into_iter()
        .map(|(x, y)| (50.0 + (x - 50.0) / FRAME_TO_IMAGE_X, y))
        .collect()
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
    fn rows_are_centered_and_inside_the_tree() {
        for count in 1..=congratis_domain::MAX_CAMPAIGN_PARTICIPANTS as usize {
            let points = ornament_positions_in_image(count);
            for (x, y) in &points {
                assert!(
                    (x - AXIS_X).abs() <= tree_half_width(*y),
                    "x={x} y={y} count={count}"
                );
            }
            let mut ys: Vec<f64> = points.iter().map(|p| p.1).collect();
            ys.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
            for pair in ys.windows(3) {
                assert!(((pair[1] - pair[0]) - (pair[2] - pair[1])).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn twenty_ornaments_use_rows_1_2_3_4_5_5() {
        assert_eq!(row_counts(20), vec![1, 2, 3, 4, 5, 5]);
        assert_eq!(row_counts(35), vec![1, 2, 3, 4, 5, 6, 7, 7]);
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
