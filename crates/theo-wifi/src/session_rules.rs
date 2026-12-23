//! Attempt rules of the session: join, success, failure, forget.

use super::{
    Action, Actions, Attempt, Failure, MAX_SEEN, Phase, REFUSALS_BEFORE_REJECT, Session, State,
    push,
};
use crate::credentials::{Passphrase, Ssid};
use crate::known::{Security, Seen};

impl Session {
    /// Starts a manual attempt, dropping whatever was joined or tried.
    pub(super) fn connect(
        &mut self,
        ssid: Ssid,
        passphrase: Option<Passphrase>,
        actions: &mut Actions,
    ) {
        let issued = self
            .attempt
            .as_ref()
            .is_some_and(|a| a.phase != Phase::Scanning);
        if self.current.take().is_some() || issued {
            push(actions, Action::Disconnect);
        }
        self.last_failure = None;
        self.attempt_id = self.attempt_id.wrapping_add(1);
        self.state = State::Connecting;
        let seen = self.seen_security(&ssid);
        self.attempt = Some(Attempt {
            ssid,
            passphrase,
            security: Security::Open,
            manual: true,
            phase: Phase::Scanning,
        });
        match seen {
            Some(security) => self.join(security, actions),
            None => self.rescan(actions),
        }
    }

    /// Issues `Connect` for the attempt, its target seen with `security`.
    fn join(&mut self, security: Security, actions: &mut Actions) {
        let Some(attempt) = self.attempt.as_mut() else {
            return;
        };
        let stored = self.known.find(&attempt.ssid);
        let passphrase = match (&attempt.passphrase, stored) {
            _ if security == Security::Unsupported => Err(Failure::Unreachable),
            _ if security == Security::Open => Ok(Passphrase::OPEN),
            (Some(typed), _) => Ok(typed.clone()),
            // Evil-twin guard: never hand the stored secret to a weaker network.
            (None, Some(known)) if security.strength() < known.security.strength() => {
                Err(Failure::Unreachable)
            }
            (None, Some(known)) => Ok(known.passphrase.clone()),
            (None, None) => Err(Failure::WrongPassword),
        };
        match passphrase {
            Ok(passphrase) => {
                attempt.security = security;
                attempt.phase = Phase::Joining;
                push(
                    actions,
                    Action::Connect {
                        ssid: attempt.ssid.clone(),
                        passphrase,
                        security,
                    },
                );
            }
            Err(failure) => {
                self.fail(failure);
                self.rescan(actions);
            }
        }
    }

    /// Records a scan, then resumes the waiting attempt or picks one.
    pub(super) fn scan_done(&mut self, seen: heapless::Vec<Seen, MAX_SEEN>, actions: &mut Actions) {
        self.scanning = false;
        self.last_seen = seen;
        self.scanned = true;
        if let Some(attempt) = self.attempt.as_ref() {
            if attempt.phase == Phase::Scanning {
                match self.seen_security(&attempt.ssid) {
                    Some(security) => self.join(security, actions),
                    None => {
                        self.fail(Failure::Unreachable);
                        self.rescan(actions);
                    }
                }
            }
            return;
        }
        if self.current.is_some() {
            return;
        }
        let chosen = self
            .known
            .choose(&self.last_seen, &self.rejected)
            .map(|k| k.ssid.clone());
        let target = chosen.and_then(|ssid| Some((self.seen_security(&ssid)?, ssid)));
        match target {
            Some((security, ssid)) => {
                self.attempt_id = self.attempt_id.wrapping_add(1);
                self.state = State::Connecting;
                self.attempt = Some(Attempt {
                    ssid,
                    passphrase: None,
                    security,
                    manual: false,
                    phase: Phase::Scanning,
                });
                self.join(security, actions);
            }
            None => self.state = State::Offline,
        }
    }

    /// DHCP succeeded on the current attempt.
    pub(super) fn joined(&mut self, actions: &mut Actions) {
        let Some(attempt) = self.attempt.take() else {
            return;
        };
        self.rejected.retain(|s| *s != attempt.ssid);
        if self
            .refusals
            .as_ref()
            .is_some_and(|(s, _)| *s == attempt.ssid)
        {
            self.refusals = None;
        }
        if self.rejected.is_empty() {
            self.rejected_minutes = 0;
        }
        let failed_here = self
            .last_failure
            .as_ref()
            .is_some_and(|(ssid, _)| *ssid == attempt.ssid);
        if attempt.manual || failed_here {
            self.last_failure = None;
        }
        if attempt.manual {
            let passphrase = match (attempt.security, &attempt.passphrase) {
                (Security::Open, _) => Some(Passphrase::OPEN),
                (_, Some(typed)) => Some(typed.clone()),
                (_, None) => self.known.find(&attempt.ssid).map(|k| k.passphrase.clone()),
            };
            if let Some(passphrase) = passphrase {
                self.known
                    .remember(attempt.ssid.clone(), passphrase, attempt.security);
                self.save(actions);
            }
        }
        self.restarted = false;
        self.current = Some(attempt.ssid);
        self.state = State::Connected;
    }

    /// Ends the attempt with `failure`; true when a refused stored secret
    /// asks for a radio restart before the retry (t-464).
    pub(super) fn fail(&mut self, mut failure: Failure) -> bool {
        let Some(attempt) = self.attempt.take() else {
            return false;
        };
        // Only a refused stored secret marks the network: a refused typed
        // passphrase says nothing about the stored one.
        let stored_refused =
            attempt.passphrase.is_none() && self.known.find(&attempt.ssid).is_some();
        // Counted until a join: a timeout or a missed scan between two
        // refusals keeps the count, so a wrong passphrase at the edge of
        // range still surfaces (t-455).
        let countable = failure == Failure::WrongPassword
            && stored_refused
            && !self.rejected.contains(&attempt.ssid);
        let mut restart = false;
        if countable {
            // Counted only on a radio restarted since the last join or
            // refusal: a half-deaf one times out the handshake with its own
            // router (t-464). The restart asked for makes the next count.
            if !core::mem::take(&mut self.restarted) {
                failure = Failure::Unreachable;
                restart = true;
            } else {
                let refusals = match &self.refusals {
                    Some((ssid, count)) if *ssid == attempt.ssid => count.saturating_add(1),
                    _ => 1,
                };
                if refusals < REFUSALS_BEFORE_REJECT {
                    // Maybe a busy router: retry as if out of reach (t-455).
                    self.refusals = Some((attempt.ssid.clone(), refusals));
                    failure = Failure::Unreachable;
                    restart = true;
                } else {
                    self.refusals = None;
                    if self.rejected.is_full() {
                        self.rejected.remove(0);
                    }
                    let _ = self.rejected.push(attempt.ssid.clone());
                    self.rejected_minutes = 0;
                }
            }
        }
        self.state = match failure {
            Failure::WrongPassword => State::WrongPassword,
            Failure::Unreachable => State::Unreachable,
        };
        self.last_failure = Some((attempt.ssid, failure));
        restart
    }

    /// Forgets `ssid`, leaving it first when joined or tried.
    pub(super) fn forget(&mut self, ssid: &Ssid, actions: &mut Actions) {
        if !self.known.forget(ssid) {
            return;
        }
        // A forgotten network joins before it is stored again, which resets
        // its refusals.
        self.rejected.retain(|s| s != ssid);
        if self.rejected.is_empty() {
            self.rejected_minutes = 0;
        }
        let joined = self.current.as_ref() == Some(ssid);
        let tried = self.attempt.as_ref().filter(|a| a.ssid == *ssid);
        let issued = tried.is_some_and(|a| a.phase != Phase::Scanning);
        let leave = joined || tried.is_some();
        if leave {
            self.current = None;
            self.attempt = None;
            self.state = State::Offline;
        }
        if joined || issued {
            push(actions, Action::Disconnect);
        }
        self.save(actions);
        if leave {
            self.rescan(actions);
        }
    }

    /// The best security `ssid` was seen with in the last scan.
    ///
    /// Duplicate access points keep the strongest supported one;
    /// `Unsupported` only when no other is seen.
    fn seen_security(&self, ssid: &Ssid) -> Option<Security> {
        self.last_seen
            .iter()
            .filter(|s| s.ssid == *ssid)
            .map(|s| s.security)
            .max_by_key(|security| match security {
                Security::Unsupported => 0,
                supported => supported.strength() + 1,
            })
    }
}
