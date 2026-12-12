//! The agents New Sandbox offers, and the services whose accounts they sign in with.

/// An agent Pail can start a sandbox for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Agent {
    #[default]
    Codex,
    Claude,
}

impl Agent {
    /// In the order New Sandbox offers them.
    pub const ALL: [Agent; 2] = [Agent::Codex, Agent::Claude];

    /// sbx's name for it, as `sbx create` takes it and `sbx ls` lists it.
    pub fn id(self) -> &'static str {
        match self {
            Agent::Codex => "codex",
            Agent::Claude => "claude",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Agent::Codex => "Codex",
            Agent::Claude => "Claude Code",
        }
    }

    /// The service whose account it signs in with.
    pub fn service(self) -> Service {
        match self {
            Agent::Codex => Service::OpenAi,
            Agent::Claude => Service::Anthropic,
        }
    }

    /// The agent `sbx ls` lists as `id`, if Pail offers it.
    pub fn from_id(id: &str) -> Option<Agent> {
        Agent::ALL.into_iter().find(|a| a.id() == id)
    }
}

/// A service whose account sbx keeps for every sandbox (`sbx secret set SERVICE`), and adds to the
/// agent's requests as they leave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Service {
    OpenAi,
    Anthropic,
}

impl Service {
    /// In the order Settings shows them.
    pub const ALL: [Service; 2] = [Service::OpenAi, Service::Anthropic];

    /// sbx's name for it.
    pub fn id(self) -> &'static str {
        match self {
            Service::OpenAi => "openai",
            Service::Anthropic => "anthropic",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Service::OpenAi => "OpenAI",
            Service::Anthropic => "Anthropic",
        }
    }

    /// The agent that signs in with it.
    pub fn agent(self) -> Agent {
        match self {
            Service::OpenAi => Agent::Codex,
            Service::Anthropic => Agent::Claude,
        }
    }

    /// What its API keys start with, for the key field's placeholder.
    pub fn key_prefix(self) -> &'static str {
        match self {
            Service::OpenAi => "sk-",
            Service::Anthropic => "sk-ant-",
        }
    }

    /// The service sbx stores as `id`, if Pail shows it.
    pub fn from_id(id: &str) -> Option<Service> {
        Service::ALL.into_iter().find(|s| s.id() == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_agent_signs_in_with_its_own_service() {
        for agent in Agent::ALL {
            assert_eq!(agent.service().agent(), agent);
            assert_eq!(Agent::from_id(agent.id()), Some(agent));
        }
        for service in Service::ALL {
            assert_eq!(Service::from_id(service.id()), Some(service));
        }
        assert_eq!(Agent::from_id("opencode"), None);
        assert_eq!(Service::from_id("github"), None);
    }
}
