//! Questions to the user raised during a connection (unknown host key,
//! missing password…). The backend emits a `sshm://prompt` event and waits
//! for the matching answer command. Unanswered prompts expire; locking the
//! application cancels them all.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use secrecy::SecretString;
use sshm_core::{AppError, AppResult, ErrorCode, ids};
use sshm_ssh::client::{
    BoxFuture, CredentialPrompt, HostKeyDecision, HostKeyPrompt, Interaction, PROMPT_TIMEOUT, Step,
    StepStatus,
};
use tokio::sync::oneshot;

use crate::model::{
    PROGRESS_EVENT, PROMPT_CLOSED_EVENT, PROMPT_EVENT, ProgressEvent, PromptClosedEvent,
    PromptEvent,
};
use crate::state::EventSink;

enum Waiter {
    HostKey(oneshot::Sender<HostKeyDecision>),
    Credential(oneshot::Sender<Option<Vec<SecretString>>>),
}

#[derive(Default)]
pub struct PromptBroker {
    pending: Mutex<HashMap<String, Waiter>>,
}

impl PromptBroker {
    fn register(&self, w: Waiter) -> String {
        let id = ids::new_id();
        self.pending.lock().expect("prompts").insert(id.clone(), w);
        id
    }

    fn take(&self, id: &str) -> Option<Waiter> {
        self.pending.lock().expect("prompts").remove(id)
    }

    pub fn answer_host_key(&self, id: &str, decision: HostKeyDecision) -> AppResult<()> {
        match self.take(id) {
            Some(Waiter::HostKey(tx)) => {
                let _ = tx.send(decision);
                Ok(())
            }
            _ => Err(AppError::new(ErrorCode::PromptNotFound)),
        }
    }

    pub fn answer_credential(&self, id: &str, values: Option<Vec<String>>) -> AppResult<()> {
        match self.take(id) {
            Some(Waiter::Credential(tx)) => {
                let _ = tx.send(values.map(|v| v.into_iter().map(SecretString::from).collect()));
                Ok(())
            }
            _ => Err(AppError::new(ErrorCode::PromptNotFound)),
        }
    }

    /// Drops every waiter: host keys count as rejected, credentials as cancelled.
    pub fn cancel_all(&self) {
        self.pending.lock().expect("prompts").clear();
    }

    #[cfg(test)]
    pub fn pending_count(&self) -> usize {
        self.pending.lock().expect("prompts").len()
    }
}

/// [`Interaction`] implementation that routes questions to the frontend.
pub struct AppInteraction {
    pub broker: Arc<PromptBroker>,
    pub sink: Option<EventSink>,
    pub attempt_id: String,
    pub connection_name: String,
    pub group_sensitive: bool,
    /// Steps reported so far (used by the connection test report).
    pub steps: Arc<Mutex<Vec<ProgressEvent>>>,
    /// Port knocking outcome of the direct hop, for the activity log.
    pub knock: Arc<Mutex<Option<(String, crate::model::KnockOutcome)>>>,
}

impl AppInteraction {
    fn emit(&self, event: &'static str, payload: impl serde::Serialize) {
        if let (Some(sink), Ok(v)) = (&self.sink, serde_json::to_value(payload)) {
            sink(event, v);
        }
    }

    fn ask<T: Send + 'static>(
        &self,
        waiter: impl FnOnce(oneshot::Sender<T>) -> Waiter,
        prompt: serde_json::Value,
        on_drop: T,
    ) -> BoxFuture<T> {
        let (tx, rx) = oneshot::channel();
        let id = self.broker.register(waiter(tx));
        self.emit(
            PROMPT_EVENT,
            PromptEvent {
                id: id.clone(),
                attempt_id: self.attempt_id.clone(),
                connection_name: self.connection_name.clone(),
                group_sensitive: self.group_sensitive,
                prompt,
            },
        );
        let broker = self.broker.clone();
        let sink = self.sink.clone();
        Box::pin(async move {
            // Slightly shorter than the client timeout so the dialog closes first.
            let r =
                tokio::time::timeout(PROMPT_TIMEOUT - std::time::Duration::from_secs(2), rx).await;
            let out = match r {
                Ok(Ok(v)) => return v,
                Ok(Err(_)) => on_drop, // cancelled (lock)
                Err(_) => on_drop,     // expired
            };
            broker.take(&id);
            if let (Some(sink), Ok(v)) = (sink, serde_json::to_value(PromptClosedEvent { id })) {
                sink(PROMPT_CLOSED_EVENT, v);
            }
            out
        })
    }

    fn tagged(kind: &str, value: impl serde::Serialize) -> serde_json::Value {
        let mut v = serde_json::to_value(value).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            o.insert("kind".into(), kind.into());
        }
        v
    }
}

impl Interaction for AppInteraction {
    fn host_key(&self, prompt: HostKeyPrompt) -> BoxFuture<HostKeyDecision> {
        self.ask(
            Waiter::HostKey,
            Self::tagged("hostKey", prompt),
            HostKeyDecision::Reject,
        )
    }

    fn credential(&self, prompt: CredentialPrompt) -> BoxFuture<Option<Vec<SecretString>>> {
        // CredentialPrompt already carries its `kind` tag.
        self.ask(
            Waiter::Credential,
            serde_json::to_value(prompt).unwrap_or_default(),
            None,
        )
    }

    fn progress(&self, hop: &str, step: Step, status: StepStatus) {
        let ev = ProgressEvent {
            attempt_id: self.attempt_id.clone(),
            hop: hop.to_owned(),
            step: serde_json::to_value(step)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default(),
            status: serde_json::to_value(status)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default(),
            attempt: None,
        };
        self.steps.lock().expect("steps").push(ev.clone());
        self.emit(PROGRESS_EVENT, ev);
    }

    fn knock_attempt(&self, hop: &str, attempt: u32, of: u32) {
        // Live only: the report keeps the knock step's final status.
        self.emit(
            PROGRESS_EVENT,
            ProgressEvent {
                attempt_id: self.attempt_id.clone(),
                hop: hop.to_owned(),
                step: "knock".into(),
                status: "running".into(),
                attempt: Some([attempt, of]),
            },
        );
    }

    fn knock_result(&self, hop: &str, ok: bool, attempts: u32, steps: usize, elapsed_ms: u64) {
        *self.knock.lock().expect("knock") = Some((
            hop.to_owned(),
            crate::model::KnockOutcome {
                ok,
                attempts,
                steps,
                elapsed_ms,
            },
        ));
    }
}
