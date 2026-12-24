//! Port of the `ichiran/dict` package — JMdict DAO layer plus the
//! morphology / segmentation logic built on top of it.

pub mod kani_conj_form;
pub mod kani_counter_after_number;
pub mod kani_day_counters;
pub mod kani_entry_context;
pub mod kani_explanatory_n;
pub mod kani_kana_pieces;
pub mod kani_kanji_affixes;
pub mod kani_katakana_fallback;
pub mod kani_katakana_whole_word;
pub mod kani_lite_segment;
pub mod kani_lite_segment_list;
pub mod kani_lite_top_array;
pub mod kani_word_cover;
pub mod kani_lite_top_array_item;
pub mod kani_match_part;
pub mod kani_reading_table;
pub mod kani_seg_split_enum;
pub mod kani_stretched_word;
pub mod kani_two_kanji_word;
pub mod kani_unknown_katakana_run;
pub mod kani_word;
pub mod kani_word_bonus;
pub mod errata;
pub mod counters;
pub mod load;
pub mod grammar;
pub mod split;
pub mod dao;
pub mod accessors;
pub mod conj;
pub mod readings;
pub mod text_classes;
pub mod scoring;
pub mod path;
pub mod word_info;
pub mod senses;
pub mod word_info_str;
pub mod find_word_info;
#[cfg(test)]
mod kani_divergence_tests;
#[cfg(test)]
mod kani_divergence_cases_tests;
#[cfg(test)]
mod kani_number_tests;
