//! 批量重命名规则模型：规则类型、默认值、类型切换与标签 key。
//! 对应 `apps/src/features/batch-rename/rules.ts`，只含纯数据与纯函数。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleType {
    FindReplace,
    AddPrefix,
    AddSuffix,
    Sequence,
    Date,
    CaseConversion,
    InsertText,
    RemoveText,
    Template,
    Cleanup,
    Extension,
}

impl RuleType {
    pub fn as_str(self) -> &'static str {
        match self {
            RuleType::FindReplace => "findReplace",
            RuleType::AddPrefix => "addPrefix",
            RuleType::AddSuffix => "addSuffix",
            RuleType::Sequence => "sequence",
            RuleType::Date => "date",
            RuleType::CaseConversion => "caseConversion",
            RuleType::InsertText => "insertText",
            RuleType::RemoveText => "removeText",
            RuleType::Template => "template",
            RuleType::Cleanup => "cleanup",
            RuleType::Extension => "extension",
        }
    }

    pub fn parse(value: &str) -> Option<RuleType> {
        RULE_TYPES
            .iter()
            .copied()
            .find(|rule_type| rule_type.as_str() == value)
    }
}

pub const RULE_TYPES: [RuleType; 11] = [
    RuleType::FindReplace,
    RuleType::AddPrefix,
    RuleType::AddSuffix,
    RuleType::Sequence,
    RuleType::Date,
    RuleType::CaseConversion,
    RuleType::InsertText,
    RuleType::RemoveText,
    RuleType::Template,
    RuleType::Cleanup,
    RuleType::Extension,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseConversionMode {
    Uppercase,
    Lowercase,
    TitleCase,
}

impl CaseConversionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            CaseConversionMode::Uppercase => "uppercase",
            CaseConversionMode::Lowercase => "lowercase",
            CaseConversionMode::TitleCase => "titleCase",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameTarget {
    Name,
    Extension,
    FullName,
}

impl RenameTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            RenameTarget::Name => "name",
            RenameTarget::Extension => "extension",
            RenameTarget::FullName => "fullName",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenamePosition {
    Before,
    After,
    AtPosition,
}

impl RenamePosition {
    pub fn as_str(self) -> &'static str {
        match self {
            RenamePosition::Before => "before",
            RenamePosition::After => "after",
            RenamePosition::AtPosition => "atPosition",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameDateSource {
    Current,
    Created,
    Modified,
    PhotoTaken,
}

impl RenameDateSource {
    pub fn as_str(self) -> &'static str {
        match self {
            RenameDateSource::Current => "current",
            RenameDateSource::Created => "created",
            RenameDateSource::Modified => "modified",
            RenameDateSource::PhotoTaken => "photoTaken",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameAppliesTo {
    All,
    Files,
    Folders,
}

impl RenameAppliesTo {
    pub fn as_str(self) -> &'static str {
        match self {
            RenameAppliesTo::All => "all",
            RenameAppliesTo::Files => "files",
            RenameAppliesTo::Folders => "folders",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameSort {
    Input,
    Name,
    Created,
    Modified,
    PhotoTaken,
    Manual,
}

impl RenameSort {
    pub fn as_str(self) -> &'static str {
        match self {
            RenameSort::Input => "input",
            RenameSort::Name => "name",
            RenameSort::Created => "created",
            RenameSort::Modified => "modified",
            RenameSort::PhotoTaken => "photoTaken",
            RenameSort::Manual => "manual",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchRenameOptions {
    pub sort: RenameSort,
    pub descending: bool,
    pub restart_per_directory: bool,
    pub resolve_conflicts: bool,
    pub photo_sort_fallback_to_modified: bool,
}

pub fn default_options() -> BatchRenameOptions {
    BatchRenameOptions {
        sort: RenameSort::Input,
        descending: false,
        restart_per_directory: false,
        resolve_conflicts: false,
        photo_sort_fallback_to_modified: false,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchRenameRule {
    pub rule_type: RuleType,
    pub find_text: String,
    pub replace_text: String,
    pub prefix_text: String,
    pub suffix_text: String,
    pub sequence_start: i64,
    pub sequence_step: i64,
    pub sequence_padding: i64,
    pub separator: String,
    pub date_format: String,
    pub case_mode: CaseConversionMode,
    pub apply_to_extension: bool,
    pub is_enabled: bool,
    pub target: RenameTarget,
    pub use_regex: bool,
    pub case_sensitive: bool,
    pub match_occurrence: i64,
    pub placement: RenamePosition,
    pub position: i64,
    pub remove_length: i64,
    pub text: String,
    pub template_text: String,
    pub date_source: RenameDateSource,
    pub fallback_to_modified: bool,
    pub trim_whitespace: bool,
    pub collapse_whitespace: bool,
    pub normalize_separators: bool,
    pub extension_text: String,
    pub applies_to: RenameAppliesTo,
    pub file_extensions: String,
}

/// 新建一条启用中的规则，并填入后端会使用的默认值。
pub fn create_rule(rule_type: RuleType) -> BatchRenameRule {
    BatchRenameRule {
        rule_type,
        is_enabled: true,
        find_text: String::new(),
        replace_text: String::new(),
        prefix_text: String::new(),
        suffix_text: String::new(),
        sequence_start: 1,
        sequence_step: 1,
        sequence_padding: 3,
        separator: "_".to_owned(),
        date_format: "yyyy-MM-dd".to_owned(),
        case_mode: CaseConversionMode::Uppercase,
        apply_to_extension: false,
        target: RenameTarget::Name,
        use_regex: false,
        case_sensitive: false,
        match_occurrence: 0,
        placement: RenamePosition::After,
        position: 0,
        remove_length: 1,
        text: String::new(),
        template_text: "{name}_{n:000}".to_owned(),
        date_source: RenameDateSource::Current,
        fallback_to_modified: false,
        trim_whitespace: true,
        collapse_whitespace: true,
        normalize_separators: false,
        extension_text: String::new(),
        applies_to: RenameAppliesTo::All,
        file_extensions: String::new(),
    }
}

/// 切换规则类型时重置该类型的字段，只保留启用状态和适用范围。
pub fn change_rule_type(rule: &BatchRenameRule, rule_type: RuleType) -> BatchRenameRule {
    let mut next = create_rule(rule_type);
    next.is_enabled = rule.is_enabled;
    next.applies_to = rule.applies_to;
    next.file_extensions = rule.file_extensions.clone();
    next
}

pub fn rule_type_label_key(rule_type: RuleType) -> String {
    format!("batchRename.type.{}", rule_type.as_str())
}

/// 把本地规则转换成服务层契约结构（字段逐项对应）。
pub fn to_contract_rule(rule: &BatchRenameRule) -> contracts::BatchRenameRule {
    contracts::BatchRenameRule {
        kind: match rule.rule_type {
            RuleType::FindReplace => contracts::BatchRenameRuleType::FindReplace,
            RuleType::AddPrefix => contracts::BatchRenameRuleType::AddPrefix,
            RuleType::AddSuffix => contracts::BatchRenameRuleType::AddSuffix,
            RuleType::Sequence => contracts::BatchRenameRuleType::Sequence,
            RuleType::Date => contracts::BatchRenameRuleType::Date,
            RuleType::CaseConversion => contracts::BatchRenameRuleType::CaseConversion,
            RuleType::InsertText => contracts::BatchRenameRuleType::InsertText,
            RuleType::RemoveText => contracts::BatchRenameRuleType::RemoveText,
            RuleType::Template => contracts::BatchRenameRuleType::Template,
            RuleType::Cleanup => contracts::BatchRenameRuleType::Cleanup,
            RuleType::Extension => contracts::BatchRenameRuleType::Extension,
        },
        find_text: rule.find_text.clone(),
        replace_text: rule.replace_text.clone(),
        prefix_text: rule.prefix_text.clone(),
        suffix_text: rule.suffix_text.clone(),
        sequence_start: rule.sequence_start,
        sequence_step: rule.sequence_step,
        sequence_padding: rule.sequence_padding.max(0) as u32,
        separator: rule.separator.clone(),
        date_format: rule.date_format.clone(),
        case_mode: match rule.case_mode {
            CaseConversionMode::Uppercase => contracts::CaseConversionMode::Uppercase,
            CaseConversionMode::Lowercase => contracts::CaseConversionMode::Lowercase,
            CaseConversionMode::TitleCase => contracts::CaseConversionMode::TitleCase,
        },
        apply_to_extension: rule.apply_to_extension,
        is_enabled: rule.is_enabled,
        target: match rule.target {
            RenameTarget::Name => contracts::RenameTarget::Name,
            RenameTarget::Extension => contracts::RenameTarget::Extension,
            RenameTarget::FullName => contracts::RenameTarget::FullName,
        },
        use_regex: rule.use_regex,
        case_sensitive: rule.case_sensitive,
        match_occurrence: rule.match_occurrence as i32,
        placement: match rule.placement {
            RenamePosition::Before => contracts::RenamePosition::Before,
            RenamePosition::After => contracts::RenamePosition::After,
            RenamePosition::AtPosition => contracts::RenamePosition::AtPosition,
        },
        position: rule.position as i32,
        remove_length: rule.remove_length as i32,
        text: rule.text.clone(),
        template_text: rule.template_text.clone(),
        date_source: match rule.date_source {
            RenameDateSource::Current => contracts::RenameDateSource::Current,
            RenameDateSource::Created => contracts::RenameDateSource::Created,
            RenameDateSource::Modified => contracts::RenameDateSource::Modified,
            RenameDateSource::PhotoTaken => contracts::RenameDateSource::PhotoTaken,
        },
        fallback_to_modified: rule.fallback_to_modified,
        trim_whitespace: rule.trim_whitespace,
        collapse_whitespace: rule.collapse_whitespace,
        normalize_separators: rule.normalize_separators,
        extension_text: rule.extension_text.clone(),
        applies_to: match rule.applies_to {
            RenameAppliesTo::All => contracts::RenameAppliesTo::All,
            RenameAppliesTo::Files => contracts::RenameAppliesTo::Files,
            RenameAppliesTo::Folders => contracts::RenameAppliesTo::Folders,
        },
        file_extensions: rule.file_extensions.clone(),
    }
}

/// 从服务层契约结构还原本地规则（加载预设时用）。
pub fn from_contract_rule(rule: &contracts::BatchRenameRule) -> BatchRenameRule {
    BatchRenameRule {
        rule_type: match rule.kind {
            contracts::BatchRenameRuleType::FindReplace => RuleType::FindReplace,
            contracts::BatchRenameRuleType::AddPrefix => RuleType::AddPrefix,
            contracts::BatchRenameRuleType::AddSuffix => RuleType::AddSuffix,
            contracts::BatchRenameRuleType::Sequence => RuleType::Sequence,
            contracts::BatchRenameRuleType::Date => RuleType::Date,
            contracts::BatchRenameRuleType::CaseConversion => RuleType::CaseConversion,
            contracts::BatchRenameRuleType::InsertText => RuleType::InsertText,
            contracts::BatchRenameRuleType::RemoveText => RuleType::RemoveText,
            contracts::BatchRenameRuleType::Template => RuleType::Template,
            contracts::BatchRenameRuleType::Cleanup => RuleType::Cleanup,
            contracts::BatchRenameRuleType::Extension => RuleType::Extension,
        },
        find_text: rule.find_text.clone(),
        replace_text: rule.replace_text.clone(),
        prefix_text: rule.prefix_text.clone(),
        suffix_text: rule.suffix_text.clone(),
        sequence_start: rule.sequence_start,
        sequence_step: rule.sequence_step,
        sequence_padding: rule.sequence_padding as i64,
        separator: rule.separator.clone(),
        date_format: rule.date_format.clone(),
        case_mode: match rule.case_mode {
            contracts::CaseConversionMode::Uppercase => CaseConversionMode::Uppercase,
            contracts::CaseConversionMode::Lowercase => CaseConversionMode::Lowercase,
            contracts::CaseConversionMode::TitleCase => CaseConversionMode::TitleCase,
        },
        apply_to_extension: rule.apply_to_extension,
        is_enabled: rule.is_enabled,
        target: match rule.target {
            contracts::RenameTarget::Name => RenameTarget::Name,
            contracts::RenameTarget::Extension => RenameTarget::Extension,
            contracts::RenameTarget::FullName => RenameTarget::FullName,
        },
        use_regex: rule.use_regex,
        case_sensitive: rule.case_sensitive,
        match_occurrence: rule.match_occurrence as i64,
        placement: match rule.placement {
            contracts::RenamePosition::Before => RenamePosition::Before,
            contracts::RenamePosition::After => RenamePosition::After,
            contracts::RenamePosition::AtPosition => RenamePosition::AtPosition,
        },
        position: rule.position as i64,
        remove_length: rule.remove_length as i64,
        text: rule.text.clone(),
        template_text: rule.template_text.clone(),
        date_source: match rule.date_source {
            contracts::RenameDateSource::Current => RenameDateSource::Current,
            contracts::RenameDateSource::Created => RenameDateSource::Created,
            contracts::RenameDateSource::Modified => RenameDateSource::Modified,
            contracts::RenameDateSource::PhotoTaken => RenameDateSource::PhotoTaken,
        },
        fallback_to_modified: rule.fallback_to_modified,
        trim_whitespace: rule.trim_whitespace,
        collapse_whitespace: rule.collapse_whitespace,
        normalize_separators: rule.normalize_separators,
        extension_text: rule.extension_text.clone(),
        applies_to: match rule.applies_to {
            contracts::RenameAppliesTo::All => RenameAppliesTo::All,
            contracts::RenameAppliesTo::Files => RenameAppliesTo::Files,
            contracts::RenameAppliesTo::Folders => RenameAppliesTo::Folders,
        },
        file_extensions: rule.file_extensions.clone(),
    }
}

/// 把本地选项转换成服务层契约结构。
pub fn to_contract_options(options: &BatchRenameOptions) -> contracts::BatchRenameOptions {
    contracts::BatchRenameOptions {
        sort: match options.sort {
            RenameSort::Input => contracts::RenameSort::Input,
            RenameSort::Name => contracts::RenameSort::Name,
            RenameSort::Created => contracts::RenameSort::Created,
            RenameSort::Modified => contracts::RenameSort::Modified,
            RenameSort::PhotoTaken => contracts::RenameSort::PhotoTaken,
            RenameSort::Manual => contracts::RenameSort::Manual,
        },
        descending: options.descending,
        restart_per_directory: options.restart_per_directory,
        resolve_conflicts: options.resolve_conflicts,
        photo_sort_fallback_to_modified: options.photo_sort_fallback_to_modified,
    }
}

/// 从服务层契约结构还原本地选项（加载预设时用）。
pub fn from_contract_options(options: &contracts::BatchRenameOptions) -> BatchRenameOptions {
    BatchRenameOptions {
        sort: match options.sort {
            contracts::RenameSort::Input => RenameSort::Input,
            contracts::RenameSort::Name => RenameSort::Name,
            contracts::RenameSort::Created => RenameSort::Created,
            contracts::RenameSort::Modified => RenameSort::Modified,
            contracts::RenameSort::PhotoTaken => RenameSort::PhotoTaken,
            contracts::RenameSort::Manual => RenameSort::Manual,
        },
        descending: options.descending,
        restart_per_directory: options.restart_per_directory,
        resolve_conflicts: options.resolve_conflicts,
        photo_sort_fallback_to_modified: options.photo_sort_fallback_to_modified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_rule_defaults() {
        let rule = create_rule(RuleType::FindReplace);
        assert_eq!(rule.rule_type, RuleType::FindReplace);
        assert!(rule.is_enabled);
        assert_eq!(rule.sequence_start, 1);
        assert_eq!(rule.sequence_step, 1);
        assert_eq!(rule.sequence_padding, 3);
        assert_eq!(rule.separator, "_");
        assert_eq!(rule.target, RenameTarget::Name);
        assert_eq!(rule.applies_to, RenameAppliesTo::All);
        assert_eq!(rule.date_source, RenameDateSource::Current);
    }

    #[test]
    fn change_rule_type_resets_type_fields() {
        let original = BatchRenameRule {
            is_enabled: false,
            applies_to: RenameAppliesTo::Files,
            find_text: "abc".to_owned(),
            ..create_rule(RuleType::FindReplace)
        };
        let changed = change_rule_type(&original, RuleType::Sequence);
        assert_eq!(changed.rule_type, RuleType::Sequence);
        assert!(!changed.is_enabled);
        assert_eq!(changed.applies_to, RenameAppliesTo::Files);
        assert_eq!(changed.find_text, "");
        assert_eq!(changed.sequence_padding, 3);
    }

    #[test]
    fn rule_types_labels_and_default_options() {
        assert_eq!(RULE_TYPES.len(), 11);
        assert!(RULE_TYPES.contains(&RuleType::Cleanup));
        assert_eq!(
            rule_type_label_key(RuleType::AddPrefix),
            "batchRename.type.addPrefix"
        );
        let options = default_options();
        assert_eq!(options.sort, RenameSort::Input);
        assert!(!options.resolve_conflicts);
    }

    #[test]
    fn contract_rule_conversion_is_field_by_field() {
        let local = BatchRenameRule {
            rule_type: RuleType::FindReplace,
            find_text: "a".into(),
            replace_text: "b".into(),
            prefix_text: "pre_".into(),
            suffix_text: "_suf".into(),
            sequence_start: 5,
            sequence_step: 2,
            sequence_padding: 4,
            separator: "-".into(),
            date_format: "yyyyMMdd".into(),
            case_mode: CaseConversionMode::TitleCase,
            apply_to_extension: true,
            is_enabled: false,
            target: RenameTarget::FullName,
            use_regex: true,
            case_sensitive: true,
            match_occurrence: 3,
            placement: RenamePosition::AtPosition,
            position: 2,
            remove_length: 5,
            text: "hello".into(),
            template_text: "{name}".into(),
            date_source: RenameDateSource::Modified,
            fallback_to_modified: true,
            trim_whitespace: false,
            collapse_whitespace: false,
            normalize_separators: true,
            extension_text: "md".into(),
            applies_to: RenameAppliesTo::Folders,
            file_extensions: "jpg,png".into(),
        };
        let c = to_contract_rule(&local);
        assert_eq!(c.kind, contracts::BatchRenameRuleType::FindReplace);
        assert_eq!(c.find_text, "a");
        assert_eq!(c.replace_text, "b");
        assert_eq!(c.prefix_text, "pre_");
        assert_eq!(c.suffix_text, "_suf");
        assert_eq!(c.sequence_start, 5);
        assert_eq!(c.sequence_step, 2);
        assert_eq!(c.sequence_padding, 4);
        assert_eq!(c.separator, "-");
        assert_eq!(c.date_format, "yyyyMMdd");
        assert_eq!(c.case_mode, contracts::CaseConversionMode::TitleCase);
        assert!(c.apply_to_extension);
        assert!(!c.is_enabled);
        assert_eq!(c.target, contracts::RenameTarget::FullName);
        assert!(c.use_regex);
        assert!(c.case_sensitive);
        assert_eq!(c.match_occurrence, 3);
        assert_eq!(c.placement, contracts::RenamePosition::AtPosition);
        assert_eq!(c.position, 2);
        assert_eq!(c.remove_length, 5);
        assert_eq!(c.text, "hello");
        assert_eq!(c.template_text, "{name}");
        assert_eq!(c.date_source, contracts::RenameDateSource::Modified);
        assert!(c.fallback_to_modified);
        assert!(!c.trim_whitespace);
        assert!(!c.collapse_whitespace);
        assert!(c.normalize_separators);
        assert_eq!(c.extension_text, "md");
        assert_eq!(c.applies_to, contracts::RenameAppliesTo::Folders);
        assert_eq!(c.file_extensions, "jpg,png");
        assert_eq!(from_contract_rule(&c), local);
        for rule_type in RULE_TYPES {
            let local = create_rule(rule_type);
            assert_eq!(from_contract_rule(&to_contract_rule(&local)), local);
        }
    }

    #[test]
    fn contract_options_conversion_is_field_by_field() {
        let local = BatchRenameOptions {
            sort: RenameSort::PhotoTaken,
            descending: true,
            restart_per_directory: true,
            resolve_conflicts: true,
            photo_sort_fallback_to_modified: true,
        };
        let c = to_contract_options(&local);
        assert_eq!(c.sort, contracts::RenameSort::PhotoTaken);
        assert!(c.descending);
        assert!(c.restart_per_directory);
        assert!(c.resolve_conflicts);
        assert!(c.photo_sort_fallback_to_modified);
        assert_eq!(from_contract_options(&c), local);
    }

    #[test]
    fn every_rule_type_label_key_exists_in_all_locales() {
        let locales: [(&str, &str); 4] = [
            ("en", include_str!("../../locales/en/app.ftl")),
            ("fr", include_str!("../../locales/fr/app.ftl")),
            ("zh-CN", include_str!("../../locales/zh-CN/app.ftl")),
            ("zh-Hant", include_str!("../../locales/zh-Hant/app.ftl")),
        ];
        for rule_type in RULE_TYPES {
            let key = rule_type_label_key(rule_type).replace('.', "-");
            for (locale, contents) in locales {
                assert!(
                    contents
                        .lines()
                        .any(|line| line.starts_with(&format!("{key} ="))),
                    "{locale} missing {key}"
                );
            }
        }
    }
}
