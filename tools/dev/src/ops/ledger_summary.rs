//! Per-session metrics and cache breaks (`token-ledger summary`).

use super::ledger_walk::{Call, cost, family, median};

#[derive(Default)]
struct Sums {
    input: f64,
    read: f64,
    write: f64,
    out: f64,
    reas: f64,
    spent: f64,
    ctx: f64,
}

fn hit(read: f64, ctx: f64) -> f64 {
    100.0 * read / if ctx == 0.0 { 1.0 } else { ctx }
}

pub fn summary(sessions: &[(String, Vec<Call>)]) -> Vec<String> {
    let mut lines = vec![
        "session  model  calls turns  first  mean  peak  read_M write_M out_K reas_K hit%  lat_s  \
         $usd  breaks"
            .to_string(),
    ];
    let (mut total, mut count) = (Sums::default(), 0);
    let mut ordered: Vec<&(String, Vec<Call>)> = sessions.iter().collect();
    ordered.sort_by(|left, right| left.0.cmp(&right.0));

    for (session, calls) in ordered {
        let (Some(first), Some(last)) = (calls.first(), calls.last()) else {
            continue;
        };

        let ctx: Vec<f64> = calls.iter().map(|call| call.row.context() as f64).collect();
        let mut sums = Sums::default();

        for call in calls {
            let row = &call.row;
            sums.input += row.input as f64;
            sums.read += row.cache_read as f64;
            sums.write += row.cache_write as f64;
            sums.out += row.output as f64;
            sums.reas += row.reasoning as f64;
            sums.spent += cost(row);
            sums.ctx += row.context() as f64;
        }

        let mut breaks: Vec<(&str, usize)> = Vec::new();

        for call in calls.iter().filter(|call| !call.cause.is_empty()) {
            match breaks.iter_mut().find(|(name, _)| *name == call.cause) {
                Some(slot) => slot.1 += 1,
                None => breaks.push((call.cause.as_str(), 1)),
            }
        }

        breaks.sort_by_key(|(_, number)| std::cmp::Reverse(*number));
        let latency = median(&calls.iter().map(|call| call.latency).collect::<Vec<_>>());
        let peak = ctx.iter().copied().fold(f64::MIN, f64::max);
        let listed: Vec<String> = breaks
            .iter()
            .map(|(name, number)| format!("{name} {number}"))
            .collect();
        lines.push(format!(
            "{session:<8} {:<6} {:5} {:5} {:5.0}K {:4.0}K {:4.0}K {:7.1} {:7.2} {:5.0} {:6.0} \
             {:5.1} {latency:5.1} {:6.2}  {}",
            family(&last.row.model),
            calls.len(),
            last.turn,
            ctx[0] / 1e3,
            ctx.iter().sum::<f64>() / ctx.len() as f64 / 1e3,
            peak / 1e3,
            sums.read / 1e6,
            sums.write / 1e6,
            sums.out / 1e3,
            sums.reas / 1e3,
            hit(sums.read, sums.ctx),
            sums.spent,
            listed.join(", ")
        ));
        let _ = first;
        total.input += sums.input;
        total.read += sums.read;
        total.write += sums.write;
        total.out += sums.out;
        total.reas += sums.reas;
        total.spent += sums.spent;
        total.ctx += sums.ctx;
        count += calls.len();
    }

    lines.push(format!(
        "total calls {count} input {} cache_read {} cache_write {} output {} reasoning {} hit \
         {:.1}% ${:.2}",
        total.input,
        total.read,
        total.write,
        total.out,
        total.reas,
        hit(total.read, total.ctx),
        total.spent
    ));

    lines
}
