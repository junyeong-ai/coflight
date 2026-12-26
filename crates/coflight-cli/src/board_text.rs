//! The words Coflight writes on Multica, for the people following the board, in each language a
//! repository can declare. Each language keeps its words in a Project Fluent file of its own under
//! `board_text/`, and the code reaches them only through the methods [`messages`] makes, so that a
//! message or a variable the code names and the files lack does not compile or fails a test. What a
//! machine reads, such as markers, `/note` and mention links, and the shape of a comment or a table
//! are the callers', and the same in every language.
//!
//! No word that changes with the word before it, as a Korean particle does with its last sound,
//! comes right after a variable, whose value may end in any sound.

use std::sync::LazyLock;

use coflight_contract::Language;
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

use crate::agent_cli::RanIn;

/// How what a command writes on an issue reads: in which language, and as run from where.
#[derive(Debug, Clone)]
pub(crate) struct Voice {
    pub(crate) text: &'static Text,
    ran_in: RanIn,
}

impl Voice {
    pub(crate) fn new(language: Language, ran_in: RanIn) -> Self {
        Self {
            text: Text::of(language),
            ran_in,
        }
    }

    /// The fact a comment lists of where it was written from, without its list mark, or `None` where
    /// there is no session to name: in a run, and outside any agent session.
    pub(crate) fn fact(&self) -> Option<String> {
        self.ran_in
            .sessions()
            .map(|sessions| self.text.session(sessions.to_string()))
    }

    /// The marker fields naming the ids of the sessions it was written from, each after a space.
    pub(crate) fn marker_fields(&self) -> String {
        self.ran_in.marker_fields()
    }
}

/// One language's words.
pub(crate) struct Text(FluentBundle<FluentResource>);

impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Text").field(&self.0.locales).finish()
    }
}

static ENGLISH: LazyLock<Text> =
    LazyLock::new(|| Text::read(Language::English, include_str!("board_text/en.ftl")));
static KOREAN: LazyLock<Text> =
    LazyLock::new(|| Text::read(Language::Korean, include_str!("board_text/ko.ftl")));

impl Text {
    pub(crate) fn of(language: Language) -> &'static Self {
        match language {
            Language::English => &ENGLISH,
            Language::Korean => &KOREAN,
        }
    }

    fn read(language: Language, file: &str) -> Self {
        let locale: LanguageIdentifier = language
            .tag()
            .parse()
            .expect("a language's tag is a language identifier");
        let mut bundle = FluentBundle::new_concurrent(vec![locale]);
        // The marks that isolate a variable's direction would be written into the text, where a
        // person's search for a branch or a key misses it.
        bundle.set_use_isolating(false);
        let words = FluentResource::try_new(file.to_owned())
            .expect("a test reads every language's file as Fluent");
        bundle
            .add_resource(words)
            .expect("a test holds that a file names a message once");
        Self(bundle)
    }

    fn message(&self, name: &str, variables: &FluentArgs<'_>) -> String {
        let mut errors = Vec::new();
        let pattern = self
            .0
            .get_message(name)
            .and_then(|message| message.value())
            .expect("a test holds that every language has every message");
        let text = self
            .0
            .format_pattern(pattern, Some(variables), &mut errors)
            .into_owned();
        assert!(
            errors.is_empty(),
            "a test holds that a message uses the variables it is given: {name}: {errors:?}"
        );
        text
    }
}

/// Makes a method of [`Text`] for each message, named as the message is in the files and taking the
/// variables it uses there by their names.
macro_rules! messages {
    (@method $name:ident) => {
        pub(crate) fn $name(&self) -> String {
            self.message(stringify!($name), &FluentArgs::new())
        }
    };
    (@method $name:ident $($variable:ident)+) => {
        pub(crate) fn $name<'a>(
            &self,
            $($variable: impl Into<FluentValue<'a>>),+
        ) -> String {
            let variables = [$((stringify!($variable), $variable.into())),+];
            self.message(stringify!($name), &variables.into_iter().collect())
        }
    };
    ($($name:ident($($variable:ident),*);)*) => {
        impl Text {
            $(messages!(@method $name $($variable)*);)*
        }

        /// Every message, with its variables.
        #[cfg(test)]
        const MESSAGES: &[(&str, &[&str])] =
            &[$((stringify!($name), &[$(stringify!($variable)),*])),*];
    };
}

messages! {
    session(sessions);

    work_started(branch);
    work_in_review();
    work_in_review_round(round);
    work_waiting();
    work_noted();
    work_landed();
    work_dropped();
    work_branch_moved(from, to);
    work_waits_on(issues);

    branches_moved_back();
    branches_moved_back_why(from, state, to);

    roadmap_item(item, source);
    roadmap_closed_as_done(to);
    roadmap_closed_as_dropped(to);
    roadmap_closed_with_sub_issues(to);
    roadmap_reason(reason);
    roadmap_left(item);
    roadmap_left_to_close();
    roadmap_left_to_sub_issues();
    roadmap_left_reopens();
    heading_decisions();
    heading_awaits();
    heading_background();
    heading_goal();
    heading_non_goals();
    heading_impact();
    heading_acceptance_criteria();

    notice_shares(issue, count);
    notice_shares_how();
    notice_grew(issue, count);
    notice_shares_none(issue);
    notice_shares_none_how();
    notice_withdrawn(issue);
    notice_withdrawn_why();
    notice_ended(issue);
    notice_ended_why();
    notice_scope();
    notice_named_there(issue);
    notice_named_here();
    notice_planned(time);

    question_asks(issue);
    question_answer();
    question_answer_how(issue);
    question_from(issue);
    question_asked(issue);
    question_answers_come(issue);

    note_from(issue);
    note_left(issue);
    note_read(issue);

    refused();
    refused_repositories(count);
    refused_local_directory();
    refused_base_branch();
    refused_base_commit();
    refused_contract(commit, file);
    refused_setup_exited(code);
    refused_setup_signalled();
    refused_setup_timed_out(limit);
    refused_setup_output(file);
    refused_setup_not_run(reason);
    refused_argument(argument);
    refused_setting(setting);
    refused_unreadable_argument(argument, reason);
    refused_coflight_missing(path);
    refused_path(path);
    refused_codex_version(found);
    refused_codex_home();
    refused_codex_hooks(reason);
    refused_claude_settings(file);
    refused_git_directory(path);
    refused_workdir(reason);
    refused_wrapper_path(reason);
    refused_multica();
    refused_checkout();
    refused_branch();
    refused_branch_record(branch);

    doc_title();
    doc_gathered_at(time);
    doc_counts(decisions, under_way, not_started);
    doc_counts_with_plans(decisions, under_way, plans, not_started);
    doc_unread(count);
    doc_gathered_by(name);
    doc_projects(projects);
    doc_copy();
    doc_times(offset);
    doc_more(count);
    doc_person();
    doc_person_nothing();
    doc_decisions();
    doc_decisions_do();
    doc_stopped();
    doc_stopped_do();
    doc_waiting();
    doc_waiting_do();
    doc_absent();
    doc_absent_do();
    doc_left_under();
    doc_left_under_do();
    doc_departed();
    doc_departed_do();
    doc_ended();
    doc_ended_do();
    doc_areas();
    doc_outside_items();
    doc_blocked();
    doc_sharing();
    doc_sharing_how();
    doc_projects_work();
    doc_no_work();
    doc_plans(count);
    doc_not_started(count);

    column_issue();
    column_item();
    column_project();
    column_area();
    column_status();
    column_assignee();
    column_parent();
    column_recorded();
    column_comment();
    column_run();
    column_published();
    column_decisions();
    column_awaits();
    column_blockers();
    column_sub_issues();
    column_absent_since();
    column_branch();
    column_finished_item();
    column_sharing_issue();
    column_scopes();
    column_under_way();
    column_waiting();
    column_resting();
    column_not_started();
    column_next();

    cell_none();
    cell_unreadable();
    cell_resting();
    cell_no_area();
    cell_no_project();
    cell_unlisted_project(project);
    cell_not_gathered();
    cell_earlier_stage();
    cell_not_started_waiting(count, waiting);
    cell_waits(wait);
    cell_waits_and_more(wait, count);
    cell_scopes_and_more(scopes, count);
    cell_published();
    cell_published_scopes(scopes);
    cell_published_no_command();
    cell_planned(scopes);
    cell_run_running();
    cell_run_completed();
    cell_run_failed();
    cell_run_cancelled();
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// English, as run from where `ran_in` says.
    pub(crate) fn english(ran_in: RanIn) -> Voice {
        Voice::new(Language::English, ran_in)
    }

    /// Each language's words, with the file they are read from.
    fn files() -> [(&'static Text, &'static str); 2] {
        [
            (
                Text::of(Language::English),
                include_str!("board_text/en.ftl"),
            ),
            (
                Text::of(Language::Korean),
                include_str!("board_text/ko.ftl"),
            ),
        ]
    }

    /// The messages `file` declares, each on a line of its own.
    fn declared(file: &str) -> Vec<(&str, &str)> {
        file.lines()
            .filter(|line| line.starts_with(|first: char| first.is_ascii_alphabetic()))
            .map(|line| line.split_once(" = ").expect(line))
            .collect()
    }

    #[test]
    fn every_language_has_every_message_and_uses_all_its_variables() {
        for (text, file) in files() {
            let names: Vec<&str> = declared(file).into_iter().map(|(name, _)| name).collect();
            let expected: Vec<&str> = MESSAGES.iter().map(|(name, _)| *name).collect();
            assert_eq!(names, expected, "{text:?}");
            for (name, variables) in MESSAGES {
                // As one and as many, since a message may word the two apart.
                for count in [1, 2] {
                    let given: FluentArgs<'_> = variables
                        .iter()
                        .map(|variable| (*variable, FluentValue::from(count)))
                        .collect();
                    text.message(name, &given);
                }
                let given: FluentArgs<'_> = variables
                    .iter()
                    .map(|variable| (*variable, FluentValue::from(format!("<{variable}>"))))
                    .collect();
                let said = text.message(name, &given);
                for variable in *variables {
                    assert!(
                        said.contains(&format!("<{variable}>")),
                        "{text:?} {name} leaves out {variable}: {said}"
                    );
                }
            }
        }
    }

    #[test]
    fn no_korean_particle_that_follows_the_last_sound_comes_right_after_a_variable() {
        const PARTICLES: [&str; 12] = [
            "이",
            "가",
            "은",
            "는",
            "을",
            "를",
            "과",
            "와",
            "으로",
            "로",
            "이라고",
            "라고",
        ];
        for (name, words) in declared(include_str!("board_text/ko.ftl")) {
            for after in words.split('}').skip(1) {
                let word: String = after
                    .trim_start_matches('`')
                    .chars()
                    .take_while(|next| next.is_alphabetic())
                    .collect();
                assert!(!PARTICLES.contains(&word.as_str()), "{name}: {word}");
            }
        }
    }
}
