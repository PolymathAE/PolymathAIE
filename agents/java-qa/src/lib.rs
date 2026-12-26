#![forbid(unsafe_code)]
//! Read-only Java and build-tool Q&A. Only user input can produce a plan.
use agent_core::{Agent, AgentSpec, Capability, Cost, Outcome, Planner, Runtime, Task};
use agent_runtime::Pool;
use async_trait::async_trait;
use serde_json::json;

fn expand(token: &str) -> Option<&'static str> {
    Some(match token.to_ascii_lowercase().as_str() {
        "jdk" => "Java Development Kit",
        "jre" => "Java Runtime Environment",
        "jvm" => "Java Virtual Machine",
        "jit" => "just in time compiler",
        "pom" => "project object model",
        "bom" => "bill of materials",
        "gav" => "groupId artifactId version",
        "jdbc" => "Java Database Connectivity",
        "jni" => "Java Native Interface",
        "jpa" => "Jakarta Persistence",
        "jpms" => "Java Platform Module System",
        "gc" => "garbage collection",
        "npe" => "NullPointerException",
        "oome" => "OutOfMemoryError",
        "ioobe" => "IndexOutOfBoundsException",
        "cce" => "ClassCastException",
        "cnfe" => "ClassNotFoundException",
        "jar" => "Java archive",
        "war" => "web application archive",
        "jfr" => "Java Flight Recorder",
        "jmh" => "Java Microbenchmark Harness",
        "loom" => "virtual threads",
        "mvn" => "Maven",
        "gradlew" => "Gradle wrapper",
        "mvnw" => "Maven wrapper",
        "jupiter" => "JUnit Jupiter",
        "javadoc" => "Javadoc",
        "junit5" => "JUnit 5",
        _ => return None,
    })
}
fn prepare(q: &str) -> (String, Vec<String>) {
    let mut search = q.to_owned();
    let mut required = Vec::new();
    for word in q.split(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_') {
        let word = word.trim_matches('.');
        if word.is_empty() {
            continue;
        }
        if let Some(alias) = expand(word) {
            if alias.ends_with("Exception") || alias.ends_with("Error") {
                required.push(alias.to_ascii_lowercase());
            }
            if !search
                .to_ascii_lowercase()
                .contains(&alias.to_ascii_lowercase())
            {
                search.push(' ');
                search.push_str(alias);
            }
        } else if word.contains('.')
            || word.bytes().any(|b| b.is_ascii_digit())
            || word.chars().skip(1).any(|c| c.is_uppercase())
        {
            // Never infer a version or a specific class from unrelated Java prose.
            required.push(word.to_ascii_lowercase());
        }
    }
    (search, required)
}
// Auto routing can surface Rust crates and web platform docs with coincidental
// keyword overlap. These are not Java reference material.
fn unrelated_source(url: &str) -> bool {
    [
        "https://crates.io/",
        "https://docs.rs/",
        "https://developer.mozilla.org/",
    ]
    .iter()
    .any(|prefix| url.starts_with(prefix))
}
// A mention inside an installation recipe does not define a project.
fn definition_matches(question: &str, body: &str) -> bool {
    let q = question.trim_end_matches('?').to_ascii_lowercase();
    let Some(subject) = q
        .strip_prefix("what is ")
        .or_else(|| q.strip_prefix("what are "))
    else {
        return true;
    };
    let subject = subject
        .trim_start_matches("a ")
        .trim_start_matches("an ")
        .trim_start_matches("the ");
    if subject.split_whitespace().count() != 1 {
        return true;
    }
    let definition = |s: &str| {
        [" is ", " are ", " stands for ", " refers to ", " means "]
            .iter()
            .any(|verb| body.contains(&format!("{s}{verb}")))
    };
    definition(subject)
        || expand(subject).is_some_and(|alias| definition(&alias.to_ascii_lowercase()))
}
struct JavaQa(Planner);
#[async_trait]
impl Agent for JavaQa {
    fn spec(&self) -> &AgentSpec {
        self.0.spec()
    }
    async fn run(&self, task: Task, rt: &Runtime<'_>) -> Outcome {
        let (search, required) = prepare(&task.0);
        let mut result = self.0.run(Task(search), rt).await;
        // A general predicate can outrank a long class name. Retry that class
        // alone only when it is the sole identifier and budget still permits.
        if let [name] = required.as_slice() {
            let missed = result
                .answers
                .first()
                .and_then(Option::as_ref)
                .is_some_and(|a| !a.text.to_ascii_lowercase().contains(name));
            let spec = self.spec();
            if missed
                && !result.partial
                && (name.ends_with("exception") || name.ends_with("error"))
                && spec.budget.requests.saturating_sub(result.cost.requests)
                    >= rt.tool.spec().reserve.requests
            {
                let retry = AgentSpec {
                    name: spec.name,
                    goal: spec.goal,
                    tool: spec.tool,
                    grant: spec.grant,
                    max_steps: 1,
                    budget: Cost {
                        requests: spec.budget.requests - result.cost.requests,
                        tokens: 0,
                        ms: spec.budget.ms.saturating_sub(result.cost.ms),
                    },
                };
                let mut second = Planner(retry).run(Task(name.clone()), rt).await;
                result.cost.ms += second.cost.ms;
                result.cost.requests += second.cost.requests;
                result.trace.push(json!({"decision":"retry class lookup"}));
                result.trace.append(&mut second.trace);
                result.partial = second.partial;
                result.answers = second.answers;
                result.confidence = second.confidence;
            }
        }
        result.trace.insert(0, json!({"question":task.0}));
        if let Some(slot @ Some(_)) = result.answers.first_mut() {
            let answer = slot.as_ref().unwrap();
            let body = answer.text.to_ascii_lowercase();
            let missing = required.iter().any(|term| {
                !body
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_')
                    .any(|part| part.trim_matches('.') == term)
            });
            let unrelated = answer
                .citations
                .iter()
                .any(|cite| unrelated_source(&cite.url));
            let off_topic =
                self.spec().grant == Capability::NetRead && !definition_matches(&task.0, &body);
            if missing || unrelated || off_topic {
                let reason = if off_topic {
                    "no definition in evidence"
                } else if unrelated {
                    "unrelated documentation source"
                } else {
                    "missing identifier or version"
                };
                *slot = None;
                result.confidence = 0.;
                result
                    .trace
                    .push(json!({"decision":"unknown","reason":reason}));
            }
        }
        result
    }
}
/// Run one question through the audited pool with at most one rewrite.
pub async fn ask(pool: &Pool, grant: Capability, question: &str) -> std::io::Result<Outcome> {
    let question = question.trim();
    if question.is_empty()
        || question.len() > 1024
        || question.lines().count() != 1
        || prepare(question).0.len() > 4096
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "expected one question up to 1024 bytes",
        ));
    }
    let spec = AgentSpec {
        name: "java-qa",
        goal: "Find a cited Java answer or report unknown",
        tool: "ask",
        grant,
        budget: Cost {
            requests: if grant == Capability::CorpusRead {
                2
            } else {
                24
            },
            tokens: 0,
            ms: 12500,
        },
        max_steps: 1,
    };
    pool.run_with(spec, Task(question.into()), |s| JavaQa(Planner(s)))
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn online_definition_requires_more_than_a_mention() {
        assert!(!definition_matches(
            "What is Maven?",
            "install a jar file into your local maven repository"
        ));
        assert!(definition_matches(
            "What is Maven?",
            "apache maven is a build automation tool."
        ));
        assert!(definition_matches(
            "How do I install Maven?",
            "install maven by downloading a binary archive."
        ));
    }
    #[test]
    fn rust_package_is_not_java_documentation() {
        assert!(unrelated_source("https://crates.io/crates/maven-haste"));
        assert!(unrelated_source(
            "https://developer.mozilla.org/en-US/docs/Web/JavaScript"
        ));
        assert!(!unrelated_source("file:///notes/maven.txt"));
        assert!(!unrelated_source(
            "https://github.com/apache/maven/issues/1"
        ));
    }
}
