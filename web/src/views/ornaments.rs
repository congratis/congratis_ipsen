//! Раскладка игрушек на ёлке.
//!
//! Координаты задаются в процентах кадра 3:2, затем пересчитываются в проценты
//! исходной картинки 2752×1536. Это сохраняет привязку к веткам при любом размере
//! контейнера: CSS масштабирует целиком картинку и слой шаров в одном world-элементе.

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

/// Распределяет количество шаров по всем уровням ёлки.
///
/// Раньше шары добавлялись сверху вниз: при 19 участниках они занимали только
/// верхние шесть рядов, а нижняя половина ёлки оставалась пустой. Для любого
/// количества от 8 до 35 теперь сначала резервируется по одному месту на каждом
/// уровне, а остальные места распределяются пропорционально ширине ветвей.
fn row_counts(count: usize) -> [usize; 8] {
    const CAPACITY: [usize; 8] = [1, 2, 3, 4, 5, 6, 7, 7];
    const EXTRA_WEIGHT: [usize; 8] = [0, 1, 2, 3, 4, 5, 6, 6];
    const TOTAL_WEIGHT: usize = 27;

    let mut rows = [1; 8];
    let extra = count.saturating_sub(8);
    let mut allocated = 0;

    let mut remainders = Vec::with_capacity(rows.len());
    for (index, weight) in EXTRA_WEIGHT.into_iter().enumerate() {
        let weighted = extra * weight;
        let whole = weighted / TOTAL_WEIGHT;
        rows[index] += whole;
        allocated += whole;
        remainders.push((weighted % TOTAL_WEIGHT, index));
    }

    remainders.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    for (_, index) in remainders.into_iter().take(extra - allocated) {
        rows[index] += 1;
    }

    debug_assert!(rows.iter().zip(CAPACITY).all(|(used, max)| *used <= max));
    rows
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

    let count = count.min(congratis_domain::MAX_CAMPAIGN_PARTICIPANTS as usize);
    if count == 0 {
        return Vec::new();
    }

    const ROW_Y: [f64; 8] = [17.5, 27.0, 36.5, 46.0, 55.5, 65.0, 74.5, 84.0];

    // Для небольших кампаний используем компактную, но сбалансированную раскладку:
    // шары остаются внутри кроны и не выстраиваются одной вертикальной колонной.
    let small = match count {
        1 => vec![(50.0, 50.5)],
        2 => vec![(46.0, 38.0), (56.0, 62.0)],
        3 => vec![(50.0, 27.0), (43.0, 50.0), (59.0, 74.0)],
        4 => vec![(46.0, 30.0), (54.0, 30.0), (43.0, 58.0), (57.0, 58.0)],
        5 => vec![
            (50.0, 27.0),
            (44.0, 42.0),
            (56.0, 42.0),
            (40.0, 62.0),
            (60.0, 62.0),
        ],
        6 => vec![
            (47.0, 27.0),
            (53.0, 27.0),
            (42.0, 45.0),
            (58.0, 45.0),
            (40.0, 66.0),
            (60.0, 66.0),
        ],
        7 => vec![
            (50.0, 23.0),
            (44.0, 37.0),
            (56.0, 37.0),
            (40.0, 51.0),
            (60.0, 51.0),
            (42.0, 66.0),
            (58.0, 66.0),
        ],
        _ => Vec::new(),
    };
    if count < ROW_Y.len() {
        return small;
    }

    let rows = row_counts(count);
    let mut points = Vec::with_capacity(count);
    for (row, columns) in rows.into_iter().enumerate() {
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
            points.push((50.0 + offset * half_span, ROW_Y[row]));
        }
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

    #[test]
    fn small_campaigns_are_centered_across_the_crown() {
        let one = ornament_positions(1);
        assert_eq!(one, vec![(50.0, 50.5)]);

        let two = ornament_positions(2);
        assert_eq!(two, vec![(46.0, 38.0), (56.0, 62.0)]);

        let seven = ornament_positions(7);
        assert_eq!(seven.first().unwrap().1, 23.0);
        assert_eq!(seven.last().unwrap().1, 66.0);
    }

    #[test]
    fn non_default_campaign_sizes_use_every_tree_level() {
        for count in [8, 9, 19, 21, 34, 35] {
            let points = ornament_positions(count);
            assert_eq!(points.len(), count);
            assert_eq!(points.first().unwrap().1, 17.5, "count={count}");
            assert_eq!(points.last().unwrap().1, 84.0, "count={count}");
        }
    }

    #[test]
    fn row_distribution_respects_tree_capacity() {
        const CAPACITY: [usize; 8] = [1, 2, 3, 4, 5, 6, 7, 7];
        for count in 8..=35 {
            let rows = row_counts(count);
            assert_eq!(rows.iter().sum::<usize>(), count);
            assert!(rows
                .iter()
                .zip(CAPACITY)
                .all(|(used, max)| *used >= 1 && *used <= max));
        }
    }
}
