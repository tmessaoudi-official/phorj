//! An empty table entry for a type whose name is known and whose members are not collected yet.

use super::*;

impl ClassInfo {
    /// An empty-membered placeholder carrying only the declared type parameters — registered by the
    /// name-binding pre-pass (`prebind_types`) so a forward/cross-file reference to this class resolves
    /// (correct generic arity) before its members are collected. `collect_class` overwrites it with the
    /// fully-populated entry.
    pub(super) fn placeholder(type_params: Vec<String>) -> Self {
        ClassInfo {
            fields: HashMap::new(),
            iface_args: HashMap::new(),
            mutable_fields: std::collections::HashSet::new(),
            statics: HashMap::new(),
            consts: HashMap::new(),
            static_mut: std::collections::HashSet::new(),
            methods: HashMap::new(),
            set_vis: HashMap::new(),
            static_set_vis: HashMap::new(),
            hooks: HashMap::new(),
            ctor: Vec::new(),
            ctor_defaults: Vec::new(),
            ctor_param_names: Vec::new(),
            ctor_throws: Vec::new(),
            has_ctor: false,
            is_user_attribute: false, // placeholder; overwritten by `collect_class`
            ctor_vis: MemberVis::Public,
            ctor_owner: String::new(),
            type_params,
            is_abstract: false,
            field_vis: HashMap::new(),
            static_vis: HashMap::new(),
            method_vis: HashMap::new(),
            method_overload_vis: HashMap::new(),
            static_methods: std::collections::HashSet::new(),
            invoke_methods: Vec::new(),
            to_string_method: None,
        }
    }
}

impl EnumInfo {
    /// See [`ClassInfo::placeholder`] — name-binding placeholder for an enum (`enum Option<T>`).
    pub(super) fn placeholder(type_params: Vec<String>) -> Self {
        EnumInfo {
            variants: HashMap::new(),
            injected: false,
            type_params,
            backing: None,
        }
    }
}

impl InterfaceInfo {
    /// See [`ClassInfo::placeholder`] — name-binding placeholder for an interface.
    pub(super) fn placeholder(type_params: Vec<String>) -> Self {
        InterfaceInfo {
            methods: HashMap::new(),
            extends: Vec::new(),
            type_params,
        }
    }
}
