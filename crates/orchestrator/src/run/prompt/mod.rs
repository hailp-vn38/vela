//! Construction of the stable system prompt.
use crate::SkillSummary;

const BASE: &str = include_str!("base_instructions.md");

pub(crate) fn system(instructions: &str, catalog: &[SkillSummary]) -> String {
    let mut prompt = format!("{}\n\n{}", BASE.trim_end(), instructions.trim());
    if !catalog.is_empty() {
        prompt.push_str("\n\n<available_skills>\n");
        for skill in catalog {
            prompt.push_str(&format!(
                "  <skill>\n    <id>{}</id>\n    <name>{}</name>\n    <description>{}</description>\n  </skill>\n",
                crate::skill::xml_escape(&skill.id),
                crate::skill::xml_escape(&skill.name),
                crate::skill::xml_escape(&skill.description),
            ));
        }
        prompt.push_str("</available_skills>");
    }
    prompt
}

mod transcript;
pub(crate) use transcript::context_messages;
