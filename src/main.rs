/// Quick demo binary for fleet-phase.
use fleet_phase::PhaseDiagram;

fn main() {
    println!("═══ Fleet Phase Diagram Demo ═══\n");

    let n_agents: usize = 3;
    let gain = 1.0;
    let coupling = 0.30;
    let energy = 2.5;
    let correlation = 0.4;

    let pd = PhaseDiagram::new(n_agents, gain, coupling);
    let reading = pd.read(energy, correlation);

    println!("Configuration:");
    println!("  n_agents    = {n_agents}");
    println!("  gain        = {gain}");
    println!("  coupling    = {coupling}");
    println!("  energy      = {energy}");
    println!("  correlation = {correlation}");
    println!();
    println!("Reading:");
    println!("  Zone               = {}", reading.zone.name());
    println!("  Critical coupling  = {:.4}", reading.critical_coupling);
    println!("  Above gain edge?   = {}", reading.is_above_gain_edge);
    println!("  Above coupling edge? = {}", reading.is_above_coupling_edge);
    println!("  Alive?             = {}", reading.is_alive);
    println!("  Hysteresis         = {}", reading.hysteresis_state.name());
    println!("  SNR estimate       = {:.3}", reading.snr_estimate);
    println!("  Est. energy        = {:.3}", pd.estimated_energy());
    println!();

    // Show optimal points for the fleet size
    println!("Optimal points (gain, coupling) for n={n_agents}:");
    let (sg, sc) = PhaseDiagram::optimal_for_sensing(n_agents);
    println!("  Sensing:     ({sg}, {sc:.4})");
    let (rg, rc) = PhaseDiagram::optimal_for_resilience(n_agents);
    println!("  Resilience:  ({rg}, {rc:.4})");
    let (eg, ec) = PhaseDiagram::optimal_for_exploration(n_agents);
    println!("  Exploration: ({eg}, {ec:.4})");
    println!();

    // Zone scan
    println!("Zone scan for n={n_agents}, gain={gain}, coupling={coupling}:");
    for e in [0.005, 0.1, 0.5, 2.0, 5.0, 9.0] {
        let r = pd.read(e, correlation);
        println!("  E={e:.3} → {}", r.zone.name());
    }
}
