use super::*;
use image::Rgb;

fn page() -> RgbImage {
    RgbImage::from_pixel(120, 80, Rgb([250, 250, 250]))
}

#[test]
fn finds_small_dark_speck_inside_cleaned_region() {
    let mut img = page();
    for y in 30..34 {
        for x in 40..43 {
            img.put_pixel(x, y, Rgb([20, 20, 20]));
        }
    }
    let found = residual_ink_regions(&img, &[[20.0, 20.0, 80.0, 60.0]]);
    assert_eq!(found, vec![[38.0, 28.0, 45.0, 36.0]]);
}

#[test]
fn ignores_outline_crossing_the_window_and_clean_regions() {
    let mut img = page();
    for y in 0..80 {
        img.put_pixel(30, y, Rgb([10, 10, 10]));
    }
    assert!(residual_ink_regions(&img, &[[20.0, 20.0, 80.0, 60.0]]).is_empty());
    assert!(residual_ink_regions(&page(), &[[20.0, 20.0, 80.0, 60.0]]).is_empty());
}

#[test]
fn skips_textured_regions_with_many_specks() {
    let mut img = page();
    for index in 0..12u32 {
        img.put_pixel(24 + index * 4, 40, Rgb([20, 20, 20]));
        img.put_pixel(24 + index * 4, 41, Rgb([20, 20, 20]));
        img.put_pixel(25 + index * 4, 40, Rgb([20, 20, 20]));
    }
    assert!(residual_ink_regions(&img, &[[20.0, 20.0, 80.0, 60.0]]).is_empty());
}

#[test]
fn skips_dark_backgrounds() {
    let mut img = RgbImage::from_pixel(120, 80, Rgb([15, 15, 15]));
    img.put_pixel(50, 40, Rgb([250, 250, 250]));
    assert!(residual_ink_regions(&img, &[[20.0, 20.0, 80.0, 60.0]]).is_empty());
}
