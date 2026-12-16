//! One lifecycle; every state boundary is confirmed by the existing scene fixture.

use super::super::{Input, Options, Phase, Session, phase, scene};
use super::evidence::{BUFFER_SIZE, Evidence, IDLE_MS, SETTLE_MS};
use super::input::Replies;
use super::proof::{Proof, Stage, shown};
use crate::client::{Pipes, Proc};
use crate::clock::clock_ns;
use crate::common::Result;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::Duration;

pub(super) struct Workload<'a> {
    session: &'a mut Session,
    options: &'a Options,
    evidence: &'a mut Evidence,
    proof: Proof,
    replies: Replies,
    pub(super) phases: Vec<Phase>,
}

impl<'a> Workload<'a> {
    pub(super) fn new(
        session: &'a mut Session,
        options: &'a Options,
        evidence: &'a mut Evidence,
        replies: Replies,
    ) -> Self {
        Self {
            session,
            options,
            evidence,
            proof: Proof::new(options.mix.windows),
            replies,
            phases: vec![],
        }
    }

    pub(super) fn run(&mut self, input: &mut Input) -> Result<()> {
        self.wait(Stage::Empty)?;
        settle();
        self.step(Stage::Empty, input, Self::idle)?;
        self.step(Stage::Show, input, Self::show)?;
        self.step(Stage::Hide, input, |this, input| {
            this.switch(input, "Super+2", Stage::Hide)
        })?;
        self.step(Stage::Idle, input, Self::idle)?;
        self.step(Stage::Return, input, |this, input| {
            this.switch(input, "Super+1", Stage::Return)
        })?;
        self.step(Stage::Destroy, input, Self::destroy)?;
        self.step(Stage::Final, input, Self::idle)
    }

    fn step(
        &mut self,
        stage: Stage,
        input: &mut Input,
        body: impl FnOnce(&mut Self, &mut Input) -> Result<()>,
    ) -> Result<()> {
        self.evidence.begin(stage)?;
        let measured = phase::pending(stage.name(), self.session.wm_pid, input, |input| {
            body(self, input)
        })?;
        // Dumps and liveness reads stay outside the measured idle interval.
        let scene = self.wait(stage)?;
        let alive = self.alive()?;
        self.proof
            .accept(stage, &scene, alive, self.evidence.exited.len())?;
        let phase = measured.finish(input)?;
        self.evidence.observe(stage, &scene)?;
        self.phases.push(phase);
        Ok(())
    }

    fn alive(&self) -> Result<usize> {
        let mut alive = 0;
        for &pid in &self.evidence.clients {
            if !self.evidence.exited.contains(&pid) {
                if !self.session.client_alive(pid)? {
                    return Err(format!("fixture client {pid} exited before destruction"));
                }
                alive += 1;
            }
        }
        Ok(alive)
    }

    fn wait(&self, stage: Stage) -> Result<scene::Scene> {
        let alive = self.alive()?;
        scene::wait(self.session, stage.name(), |scene| {
            self.proof
                .check(stage, scene, alive, self.evidence.exited.len())
                .is_ok()
        })
    }

    fn idle(&mut self, _input: &mut Input) -> Result<()> {
        std::thread::sleep(Duration::from_millis(IDLE_MS));
        Ok(())
    }

    fn show(&mut self, _input: &mut Input) -> Result<()> {
        let environment = [
            ("WM_BENCH_SIZE", BUFFER_SIZE),
            ("WM_BENCH_BUFFER", "shm"),
            ("WM_BENCH_BUFFER_SCALE", "2"),
            ("WM_BENCH_DAMAGE", "full"),
            ("WM_BENCH_CONTENT", "terminal"),
            ("WM_BENCH_SHADOW", "0"),
        ];
        for count in 1..=self.options.mix.windows {
            let client = quiet(
                self.session,
                &self.options.bin,
                &["surface", "still", "hidden-workspace"],
                &environment,
            )?;
            self.evidence.clients.push(client.pid);
            self.evidence.save()?;
            scene::wait(self.session, "static window placement", |scene| {
                shown(scene, count)
            })?;
        }
        settle();
        Ok(())
    }

    fn switch(&mut self, input: &mut Input, key: &str, stage: Stage) -> Result<()> {
        let start = clock_ns()?;
        self.replies.tap(input, key)?;
        self.wait(stage)?;
        self.evidence.confirmed(stage, start, clock_ns()?)?;
        settle();
        Ok(())
    }

    fn destroy(&mut self, _input: &mut Input) -> Result<()> {
        for pid in self.evidence.clients.clone() {
            self.session.terminate_client(pid, Duration::from_secs(8))?;
            self.evidence.exited.push(pid);
            self.evidence.save()?;
        }
        self.wait(Stage::Destroy)?;
        settle();
        Ok(())
    }
}

fn settle() {
    std::thread::sleep(Duration::from_millis(SETTLE_MS));
}

/// A `wm-bench` client whose stdout nobody reads: drain it so it never blocks.
fn quiet(session: &mut Session, bin: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<Proc> {
    let env: Vec<(String, String)> = env
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect();
    let pipes = Pipes {
        stdin: false,
        stdout: true,
        stderr: false,
    };
    let mut proc = session.spawn(&bin.join("wm-bench"), args, &env, pipes)?;
    drain(proc.stdout.take().ok_or("client stdout")?);

    Ok(proc)
}

fn drain(stream: impl Read + Send + 'static) {
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut BufReader::new(stream), &mut std::io::sink());
    });
}
