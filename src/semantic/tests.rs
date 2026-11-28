//! Unit tests of the semantic module: choosing the closest name.

use super::name_suggestion::closest_name;

#[test]
fn offers_the_unique_closest_name() {
    assert_eq!(closest_name("heigth", ["width", "height"]), Some("height".to_owned()));
    assert_eq!(closest_name("valu", ["value", "factor"]), Some("value".to_owned()));
}

#[test]
fn a_case_difference_counts_as_a_match() {
    assert_eq!(closest_name("Height", ["height", "width"]), Some("height".to_owned()));
}

#[test]
fn two_equally_close_names_offer_nothing() {
    assert_eq!(closest_name("lengtx", ["length", "lengty"]), None);
}

#[test]
fn a_repeated_candidate_is_not_a_tie() {
    assert_eq!(closest_name("lengtx", ["length", "length"]), Some("length".to_owned()));
}

#[test]
fn a_closer_name_wins_over_a_farther_one() {
    assert_eq!(closest_name("colour", ["color", "colo"]), Some("color".to_owned()));
}

#[test]
fn distance_is_limited_to_two_and_a_third_of_the_length() {
    assert_eq!(closest_name("x", ["y"]), None);
    assert_eq!(closest_name("abc", ["abd"]), Some("abd".to_owned()));
    assert_eq!(closest_name("ab", ["ac"]), None);
    assert_eq!(closest_name("abcdefghi", ["abcdefgxy"]), Some("abcdefgxy".to_owned()));
    assert_eq!(closest_name("abcdefghijkl", ["abcdefghxyz"]), None);
    assert_eq!(closest_name("scale", ["factor", "value"]), None);
}

#[test]
fn the_misspelled_name_itself_is_not_offered() {
    assert_eq!(closest_name("value", ["value"]), None);
}
