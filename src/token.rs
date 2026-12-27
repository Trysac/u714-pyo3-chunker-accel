/// Counts tokens as Unicode characters divided by 4, rounded up.
#[must_use]
pub fn default_token_counter(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}
