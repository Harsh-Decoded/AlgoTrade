//! The visible brand (decision 0022): read from brand/brand.json at compile time, checked by build.rs.

use serde::Deserialize;

const BRAND_JSON: &str = include_str!("../../brand/brand.json");

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Brand {
    /// The window title and every product name the person sees.
    pub product: String,
    /// The user data folder's name.
    pub data_folder: String,
}

impl Brand {
    pub fn load() -> Self {
        serde_json::from_str(BRAND_JSON).expect("build.rs checks brand/brand.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_brand_file() {
        let brand = Brand::load();
        assert!(!brand.product.is_empty());
        assert!(!brand.data_folder.is_empty());
    }
}
