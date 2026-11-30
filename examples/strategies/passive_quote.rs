//! Deterministic replay of a passive quoting session. Each event is consumed once.
use sodex_sdk::{
    Decimal, Market, Network,
    trading::{
        signing::{OrderKind, OrderRequest, Side, TimeInForce},
        types::Symbol,
    },
};
use std::collections::BTreeMap;

#[derive(Debug)]
enum State {
    Idle,
    Unknown(String),
    Resting(String),
}

struct SideState {
    side: Side,
    state: State,
}

struct Replay {
    venue: BTreeMap<String, Decimal>,
    sides: [SideState; 2],
    sequence: u32,
    book_ready: bool,
    market: Symbol,
}

impl Replay {
    fn quote(&mut self, bid: Decimal, ask: Decimal) -> sodex_sdk::Result<()> {
        if !self.book_ready {
            println!("book invalid; waiting for snapshot");
            return Ok(());
        }
        for side in &mut self.sides {
            if !matches!(side.state, State::Idle) {
                continue;
            }
            self.sequence += 1;
            let id = format!("demo-{}", self.sequence);
            let price = if side.side == Side::Buy { bid } else { ask };
            let request = OrderRequest {
                account_id: 1,
                client_order_id: id.clone(),
                side: side.side,
                reduce_only: false,
                order: OrderKind::Limit {
                    price,
                    quantity: Decimal::new(1, 3),
                    time_in_force: TimeInForce::PostOnly,
                },
            };
            let action = request.prepare(Network::Testnet, Market::Perps, &self.market)?;
            self.venue.insert(id.clone(), price);
            // The first accepted order loses its reply.
            side.state = if self.sequence == 1 {
                State::Unknown(id)
            } else {
                State::Resting(id)
            };
            println!("post-only {} -> {:?}", action.reference(), side.state);
        }
        Ok(())
    }
    fn reconcile(&mut self) {
        for side in &mut self.sides {
            if let State::Unknown(id) = &side.state
                && self.venue.contains_key(id)
            {
                println!("original order found: {id}");
                side.state = State::Resting(id.clone());
            }
        }
    }
    fn fill(&mut self, id: &str) {
        self.venue.remove(id);
        for side in &mut self.sides {
            if matches!(&side.state,State::Resting(active)|State::Unknown(active) if active==id) {
                println!("fill {id}");
                side.state = State::Idle;
            }
        }
    }
    fn cleanup(&mut self) {
        for side in &mut self.sides {
            if let State::Resting(id) | State::Unknown(id) = &side.state {
                self.venue.remove(id);
            }
            side.state = State::Idle;
        }
    }
}

fn replay() -> Result<(), Box<dyn std::error::Error>> {
    let mut sim = Replay {
        market: serde_json::from_str(include_str!("../../tests/fixtures/symbol.json"))?,
        book_ready: true,
        sequence: 0,
        venue: BTreeMap::from([("other-session".into(), Decimal::ONE)]),
        sides: [
            SideState {
                side: Side::Buy,
                state: State::Idle,
            },
            SideState {
                side: Side::Sell,
                state: State::Idle,
            },
        ],
    };
    let bid = 50_000.into();
    let ask = 50_005.into();
    sim.quote(bid, ask)?;
    sim.quote(bid, ask)?;
    assert_eq!(sim.sequence, 2);
    sim.book_ready = false;
    sim.fill("demo-2");
    sim.quote(bid, ask)?;
    assert_eq!(sim.sequence, 2);
    sim.reconcile();
    sim.book_ready = true;
    sim.quote(bid, ask)?;
    assert_eq!(sim.sequence, 3);
    sim.cleanup();
    assert_eq!(sim.venue.keys().collect::<Vec<_>>(), ["other-session"]);
    println!("original bid submitted once; foreign order preserved");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    replay()
}

#[test]
fn recover_without_duplicate() {
    replay().unwrap();
}
