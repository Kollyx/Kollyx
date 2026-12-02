macro_rules! embedded_modules {
    ($($module:literal),+ $(,)?) => {
        pub(super) fn source(name: &str) -> Option<(&'static str, &'static str)> {
            match name {
                $($module => Some(($module, include_str!(concat!("../../stdlib/", $module, ".kxp")))),)+
                _ => None,
            }
        }

        pub fn all_sources() -> &'static [(&'static str, &'static str)] {
            &[
                $(($module, include_str!(concat!("../../stdlib/", $module, ".kxp"))),)+
            ]
        }
    };
}

embedded_modules!(
    "all",
    "core",
    "logic",
    "classical",
    "function",
    "products",
    "eq",
    "bool",
    "nat",
    "arith",
    "naturals",
    "integers",
    "rationals",
    "collections",
    "algebra",
    "sets",
    "real",
    "analysis",
    "linalg",
    "order",
    "divisibility",
    "lists",
    "relations",
    "groups",
    "extensionality",
    "quot",
    "wellfounded",
    "int_ring",
    "rat_ring",
    "rat_metric",
    "rat_bounds",
    "rat_value",
    "real_ring",
    "classes",
    "decidable",
    "ring",
    "real_value",
    "finsets",
    "topology",
    "category",
);
