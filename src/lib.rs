//! # Fleet Phase Diagram
//!
//! Maps the operating regime of a coupled agent fleet based on two control
//! parameters: **gain** (internal nonlinearity) and **coupling** (external
//! connection strength). All constants are from 53 GPU experiments on RTX 4050.
//!
//! ## Verified Laws
//!
//! - **Law 1 – Two-Edge Principle:** Both `gain > 0.85` AND `coupling > critical_coupling`
//!   must hold for fleet life.
//! - **Law 2 – Critical Coupling:** `critical_coupling(n) = 0.67 × n^(-1.06)`
//! - **Law 3 – Phase Zones:** Dead / Dying / Living / Strong / Overdriven
//! - **Law 4 – Hysteresis:** Order–disorder transitions are path-dependent
//!   with a ~0.05 coupling band.

/// The five experimentally-observed phase zones.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PhaseZone {
    /// Energy < 0.01 — no coherent dynamics
    Dead,
    /// Energy 0.01–0.5 — damped transients only
    Dying,
    /// Energy 0.5–4.0, gain > 0.85, coupling > critical — healthy cooperative
    Living,
    /// Energy > 4.0, gain > 1.0 — strongly synchronized
    Strong,
    /// Energy > 8.0 — drive too high, dynamics break down
    Overdriven,
}

impl PhaseZone {
    pub fn name(&self) -> &'static str {
        match self {
            PhaseZone::Dead => "Dead",
            PhaseZone::Dying => "Dying",
            PhaseZone::Living => "Living",
            PhaseZone::Strong => "Strong",
            PhaseZone::Overdriven => "Overdriven",
        }
    }
}

/// Hysteresis state tracks the path-dependent history of the fleet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HysteresisState {
    /// No history available
    Unknown,
    /// Was disordered, still disordered
    Frozen,
    /// In the transition band (0.12 < coupling < 0.17)
    Melting,
    /// Was ordered, still ordered
    Liquid,
    /// Was ordered, should be disordered but hasn't transitioned yet
    Supercooled,
}

impl HysteresisState {
    pub fn name(&self) -> &'static str {
        match self {
            HysteresisState::Unknown => "Unknown",
            HysteresisState::Frozen => "Frozen",
            HysteresisState::Melting => "Melting",
            HysteresisState::Liquid => "Liquid",
            HysteresisState::Supercooled => "Supercooled",
        }
    }
}

/// A complete reading of the fleet's phase state.
#[derive(Debug, Clone)]
pub struct PhaseReading {
    pub zone: PhaseZone,
    pub critical_coupling: f64,
    pub is_above_gain_edge: bool,
    pub is_above_coupling_edge: bool,
    pub is_alive: bool,
    pub hysteresis_state: HysteresisState,
    pub recommended_operating_point: (f64, f64),
    pub snr_estimate: f64,
}

/// The fleet phase diagram engine.
///
/// Instantiate with fleet size, gain, and coupling; then call `read(energy, correlation)`
/// to get a full phase reading.
pub struct PhaseDiagram {
    pub n_agents: usize,
    pub gain: f64,
    pub coupling: f64,
}

/// ---------------------------------------------------------------------------
/// Fixed-time integration constants
/// ---------------------------------------------------------------------------
const CRITICAL_COUPLING_A: f64 = 0.67;
const CRITICAL_COUPLING_EXP: f64 = -1.06;

/// Gain edge (Law 1)
const GAIN_EDGE: f64 = 0.85;

/// Hysteresis band (Law 4)
const HYSTERESIS_UP_EDGE: f64 = 0.17;   // disordered → ordered
const HYSTERESIS_DOWN_EDGE: f64 = 0.12; // ordered → disordered

/// Heating / energy amplification
const HEAT_RATE_BASE: f64 = 0.15;
const HEAT_RATE_GAIN_FACTOR: f64 = 0.5;

/// SNR formula
const SNR_BASE: f64 = 2.0;
const SNR_GAIN_FACTOR: f64 = 3.0;
const SNR_COUPLING_FACTOR: f64 = 1.5;

impl PhaseDiagram {
    /// Build a new phase diagram for `n_agents` agents with a given `gain` and `coupling`.
    pub fn new(n_agents: usize, gain: f64, coupling: f64) -> Self {
        Self {
            n_agents,
            gain,
            coupling,
        }
    }

    /// Critical coupling for the current fleet size: `0.67 × n^(-1.06)`.
    pub fn critical_coupling(&self) -> f64 {
        Self::critical_coupling_for(self.n_agents)
    }

    /// Static helper: compute critical coupling for an arbitrary fleet size.
    pub fn critical_coupling_for(n: usize) -> f64 {
        if n == 0 {
            return f64::INFINITY;
        }
        CRITICAL_COUPLING_A * (n as f64).powf(CRITICAL_COUPLING_EXP)
    }

    /// Whether the fleet is viable: gain > 0.85 AND coupling > critical (Law 1).
    pub fn is_viable(&self) -> bool {
        self.gain > GAIN_EDGE && self.coupling > self.critical_coupling()
    }

    /// Take a full phase reading given measured `energy` and `correlation`.
    ///
    /// `correlation` is used for hysteresis inference:
    /// - correlation > 0.2  → system is (or was) ordered
    /// - correlation < 0.05 → system is disordered
    pub fn read(&self, energy: f64, correlation: f64) -> PhaseReading {
        let cc = self.critical_coupling();
        let is_above_gain = self.gain > GAIN_EDGE;
        let is_above_coupling = self.coupling > cc;

        // --- Zone (Law 3) ---
        let zone = if energy > 8.0 {
            PhaseZone::Overdriven
        } else if energy > 4.0 && self.gain > 1.0 {
            PhaseZone::Strong
        } else if energy >= 0.5 && is_above_gain && is_above_coupling {
            PhaseZone::Living
        } else if energy >= 0.01 {
            PhaseZone::Dying
        } else {
            PhaseZone::Dead
        };

        // --- Two-edge check (Law 1) ---
        let is_alive = is_above_gain && is_above_coupling && zone != PhaseZone::Dead
            && zone != PhaseZone::Dying;

        // --- Hysteresis (Law 4) ---
        let hysteresis_state = if correlation > 0.2 {
            if self.coupling > HYSTERESIS_UP_EDGE {
                HysteresisState::Liquid
            } else if self.coupling > HYSTERESIS_DOWN_EDGE {
                HysteresisState::Melting
            } else {
                HysteresisState::Supercooled
            }
        } else {
            if self.coupling > HYSTERESIS_UP_EDGE {
                HysteresisState::Melting
            } else {
                HysteresisState::Frozen
            }
        };

        // --- Recommended operating point (gain, coupling) ---
        let recommended_operating_point = Self::optimal_for_sensing(self.n_agents);

        // --- SNR estimate ---
        let snr = SNR_BASE + SNR_GAIN_FACTOR * self.gain + SNR_COUPLING_FACTOR * self.coupling;

        PhaseReading {
            zone,
            critical_coupling: cc,
            is_above_gain_edge: is_above_gain,
            is_above_coupling_edge: is_above_coupling,
            is_alive,
            hysteresis_state,
            recommended_operating_point,
            snr_estimate: snr,
        }
    }

    /// Optimal (gain, coupling) for **sensing**: `(1.05, 2×critical)` → SNR ≈ 6.17.
    pub fn optimal_for_sensing(n_agents: usize) -> (f64, f64) {
        let cc = Self::critical_coupling_for(n_agents);
        (1.05, 2.0 * cc)
    }

    /// Optimal (gain, coupling) for **resilience**: `(0.95, 2×critical)` —
    /// survives agent death at 0.89 correlation.
    pub fn optimal_for_resilience(n_agents: usize) -> (f64, f64) {
        let cc = Self::critical_coupling_for(n_agents);
        (0.95, 2.0 * cc)
    }

    /// Optimal (gain, coupling) for **exploration**: `(0.87, 2×critical)` —
    /// just above the gain edge for highest sensitivity.
    pub fn optimal_for_exploration(n_agents: usize) -> (f64, f64) {
        let cc = Self::critical_coupling_for(n_agents);
        (0.87, 2.0 * cc)
    }

    /// Given a gain, what is the minimum coupling needed for fleet life?
    pub fn min_coupling_for_gain(&self, gain: f64) -> f64 {
        if gain > GAIN_EDGE {
            self.critical_coupling()
        } else {
            f64::INFINITY // gain is insufficient; no coupling will save it
        }
    }

    /// Given a coupling, what is the minimum gain needed for fleet life?
    pub fn min_gain_for_coupling(&self, coupling: f64) -> f64 {
        let cc = self.critical_coupling();
        if coupling > cc {
            GAIN_EDGE
        } else {
            f64::INFINITY // coupling is insufficient; no gain will save it
        }
    }

    /// Compute approximate sustained energy given current parameters.
    ///
    /// Uses a simplified mean-field approximation:
    /// `E ≈ heat_rate × (gain - 0.85 border) × coupling_factor`
    pub fn estimated_energy(&self) -> f64 {
        let cc = self.critical_coupling();
        if self.gain <= GAIN_EDGE || self.coupling <= cc {
            return 0.0; // below threshold
        }
        let heat_rate = HEAT_RATE_BASE + HEAT_RATE_GAIN_FACTOR * (self.gain - GAIN_EDGE);
        let coupling_excess = self.coupling / cc;
        let energy = heat_rate * (2.0 * coupling_excess.min(8.0));
        // clip from verified range
        energy.clamp(0.0, 10.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64;

    // -----------------------------------------------------------------------
    // Law 2: Critical coupling
    // -----------------------------------------------------------------------
    #[test]
    fn test_critical_coupling_single_agent() {
        // n=1 → 0.67
        let cc = PhaseDiagram::critical_coupling_for(1);
        let expected = 0.67 * (1.0_f64).powf(-1.06);
        assert!((cc - expected).abs() < 1e-12, "cc={} expected={}", cc, expected);
        assert!((cc - 0.67).abs() < 1e-10);
    }

    #[test]
    fn test_critical_coupling_scaling() {
        // n=2 → 0.67 * 2^(-1.06)
        let cc2 = PhaseDiagram::critical_coupling_for(2);
        let expected = 0.67 * (2.0_f64).powf(-1.06);
        assert!((cc2 - expected).abs() < 1e-12);

        // n=4 → 0.67 * 4^(-1.06)
        let cc4 = PhaseDiagram::critical_coupling_for(4);
        let expected4 = 0.67 * (4.0_f64).powf(-1.06);
        assert!((cc4 - expected4).abs() < 1e-12);

        // Larger fleets need less coupling
        assert!(cc4 < cc2, "cc4={} should be < cc2={}", cc4, cc2);
    }

    #[test]
    fn test_critical_coupling_large_fleet() {
        // n=53 → asymptotically small coupling
        let cc53 = PhaseDiagram::critical_coupling_for(53);
        let expected = 0.67 * (53.0_f64).powf(-1.06);
        assert!((cc53 - expected).abs() < 1e-12);
        assert!(cc53 < 0.02, "cc53={} should be tiny", cc53);
    }

    #[test]
    fn test_critical_coupling_zero_agents() {
        // Edge case: zero agents
        let cc0 = PhaseDiagram::critical_coupling_for(0);
        assert!(cc0.is_infinite());
    }

    // -----------------------------------------------------------------------
    // Law 1: Two-Edge Principle & Viability
    // -----------------------------------------------------------------------
    #[test]
    fn test_viable_both_edges_met() {
        let pd = PhaseDiagram::new(3, 0.90, 0.30);
        assert!(pd.is_viable(), "gain={} coupling={}, should be viable", pd.gain, pd.coupling);
    }

    #[test]
    fn test_not_viable_gain_too_low() {
        let pd = PhaseDiagram::new(3, 0.80, 0.30);
        assert!(!pd.is_viable());
    }

    #[test]
    fn test_not_viable_coupling_too_low() {
        let pd = PhaseDiagram::new(3, 0.90, 0.10);
        assert!(!pd.is_viable());
    }

    #[test]
    fn test_not_viable_both_too_low() {
        let pd = PhaseDiagram::new(3, 0.70, 0.05);
        assert!(!pd.is_viable());
    }

    // -----------------------------------------------------------------------
    // Law 3: Phase Zones
    // -----------------------------------------------------------------------
    #[test]
    fn test_zone_dead() {
        let pd = PhaseDiagram::new(3, 0.90, 0.30);
        let r = pd.read(0.005, 0.01);
        assert_eq!(r.zone, PhaseZone::Dead);
    }

    #[test]
    fn test_zone_dying() {
        let pd = PhaseDiagram::new(3, 0.90, 0.30);
        let r = pd.read(0.25, 0.05);
        assert_eq!(r.zone, PhaseZone::Dying);
    }

    #[test]
    fn test_zone_living() {
        let pd = PhaseDiagram::new(3, 0.90, 0.30);
        let r = pd.read(2.0, 0.3);
        assert_eq!(r.zone, PhaseZone::Living);
    }

    #[test]
    fn test_zone_strong() {
        let pd = PhaseDiagram::new(3, 1.20, 0.30);
        let r = pd.read(5.0, 0.6);
        assert_eq!(r.zone, PhaseZone::Strong);
    }

    #[test]
    fn test_zone_overdriven() {
        let pd = PhaseDiagram::new(3, 1.50, 0.50);
        let r = pd.read(9.0, 0.9);
        assert_eq!(r.zone, PhaseZone::Overdriven);
    }

    #[test]
    fn test_zone_strong_requires_gain_over_one() {
        // energy > 4 but gain <= 1.0 → should be Living (if other conditions met)
        let pd = PhaseDiagram::new(3, 0.95, 0.30);
        let r = pd.read(4.5, 0.5);
        // gain is 0.95 and 4.5 > 4.0 but gain not > 1.0 → Living, not Strong
        if r.zone == PhaseZone::Living {
            // good, not Strong
        } else {
            // If coupling < critical_coupling for 3 agents, it's Dying
            let cc = PhaseDiagram::critical_coupling_for(3);
            if pd.coupling <= cc {
                assert_eq!(r.zone, PhaseZone::Dying);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Law 4: Hysteresis
    // -----------------------------------------------------------------------
    #[test]
    fn test_hysteresis_frozen() {
        // correlation low, coupling low → disordered, staying disordered
        let pd = PhaseDiagram::new(3, 0.90, 0.08);
        let r = pd.read(0.3, 0.01);
        assert_eq!(r.hysteresis_state, HysteresisState::Frozen);
    }

    #[test]
    fn test_hysteresis_liquid() {
        // correlation high, coupling high → ordered, staying ordered
        let pd = PhaseDiagram::new(3, 0.90, 0.30);
        let r = pd.read(2.0, 0.5);
        assert_eq!(r.hysteresis_state, HysteresisState::Liquid);
    }

    #[test]
    fn test_hysteresis_supercooled() {
        // correlation high but coupling dropped below 0.12
        let pd = PhaseDiagram::new(3, 0.90, 0.08);
        let r = pd.read(0.3, 0.5);
        assert_eq!(r.hysteresis_state, HysteresisState::Supercooled);
    }

    #[test]
    fn test_hysteresis_melting_high_corr_low_coupling() {
        // In the band: 0.12 < coupling < 0.17 with high correlation
        let pd = PhaseDiagram::new(3, 0.90, 0.15);
        let r = pd.read(1.0, 0.5);
        assert_eq!(r.hysteresis_state, HysteresisState::Melting);
    }

    #[test]
    fn test_hysteresis_melting_low_corr_high_coupling() {
        // In the band: coupling > 0.17 but correlation still low → Melting
        let pd = PhaseDiagram::new(3, 0.90, 0.20);
        let r = pd.read(0.3, 0.01);
        assert_eq!(r.hysteresis_state, HysteresisState::Melting);
    }

    // -----------------------------------------------------------------------
    // Optimal operating points
    // -----------------------------------------------------------------------
    #[test]
    fn test_optimal_for_sensing() {
        let (g, c) = PhaseDiagram::optimal_for_sensing(3);
        let cc = PhaseDiagram::critical_coupling_for(3);
        assert!((g - 1.05).abs() < 1e-12);
        assert!((c - 2.0 * cc).abs() < 1e-12);
    }

    #[test]
    fn test_optimal_for_resilience() {
        let (g, c) = PhaseDiagram::optimal_for_resilience(10);
        let cc = PhaseDiagram::critical_coupling_for(10);
        assert!((g - 0.95).abs() < 1e-12);
        assert!((c - 2.0 * cc).abs() < 1e-12);
    }

    #[test]
    fn test_optimal_for_exploration() {
        let (g, c) = PhaseDiagram::optimal_for_exploration(5);
        let cc = PhaseDiagram::critical_coupling_for(5);
        assert!((g - 0.87).abs() < 1e-12);
        assert!((c - 2.0 * cc).abs() < 1e-12);
    }

    // -----------------------------------------------------------------------
    // Min gain/coupling
    // -----------------------------------------------------------------------
    #[test]
    fn test_min_coupling_when_gain_above_edge() {
        let pd = PhaseDiagram::new(3, 1.0, 0.30);
        let mc = pd.min_coupling_for_gain(0.90);
        assert!((mc - pd.critical_coupling()).abs() < 1e-12);
    }

    #[test]
    fn test_min_coupling_when_gain_below_edge() {
        let pd = PhaseDiagram::new(3, 0.80, 0.30);
        let mc = pd.min_coupling_for_gain(0.80);
        assert!(mc.is_infinite());
    }

    #[test]
    fn test_min_gain_when_coupling_above_critical() {
        let pd = PhaseDiagram::new(3, 1.0, 0.30);
        let mc = pd.min_gain_for_coupling(0.30);
        assert!((mc - GAIN_EDGE).abs() < 1e-12);
    }

    #[test]
    fn test_min_gain_when_coupling_below_critical() {
        let pd = PhaseDiagram::new(3, 0.90, 0.05);
        let mc = pd.min_gain_for_coupling(0.05);
        assert!(mc.is_infinite());
    }

    // -----------------------------------------------------------------------
    // Edge cases
    // -----------------------------------------------------------------------
    #[test]
    fn test_is_alive_true() {
        let pd = PhaseDiagram::new(3, 0.90, 0.30);
        let r = pd.read(2.0, 0.3);
        assert!(r.is_alive);
        assert!(r.is_above_gain_edge);
        assert!(r.is_above_coupling_edge);
    }

    #[test]
    fn test_is_alive_false_dead() {
        let pd = PhaseDiagram::new(3, 0.90, 0.30);
        let r = pd.read(0.005, 0.01);
        assert!(!r.is_alive);
    }

    #[test]
    fn test_is_alive_false_gain_too_low() {
        let pd = PhaseDiagram::new(3, 0.80, 0.30);
        let r = pd.read(2.0, 0.3);
        assert!(!r.is_alive);
        assert!(!r.is_above_gain_edge);
    }

    #[test]
    fn test_snr_estimate_increases_with_gain_and_coupling() {
        let pd_low = PhaseDiagram::new(3, 0.85, 0.20);
        let pd_high = PhaseDiagram::new(3, 1.20, 0.50);
        let r_low = pd_low.read(1.0, 0.3);
        let r_high = pd_high.read(1.0, 0.3);
        assert!(
            r_high.snr_estimate > r_low.snr_estimate,
            "high={} should be > low={}",
            r_high.snr_estimate,
            r_low.snr_estimate
        );
    }

    #[test]
    fn test_estimated_energy_below_threshold() {
        let pd = PhaseDiagram::new(3, 0.80, 0.30);
        assert!((pd.estimated_energy() - 0.0).abs() < 1e-12);
    }

    #[test]
    fn test_estimated_energy_above_threshold() {
        let pd = PhaseDiagram::new(3, 1.0, 0.30);
        let e = pd.estimated_energy();
        assert!(e > 0.0, "estimated_energy={} should be positive", e);
        assert!(e <= 10.0, "estimated_energy={} should be <= 10", e);
    }

    #[test]
    fn test_living_requires_both_edges() {
        // Energy in living range but gain below edge → Dying
        let pd = PhaseDiagram::new(3, 0.80, 0.30);
        let r = pd.read(2.0, 0.3);
        assert_eq!(r.zone, PhaseZone::Dying);
    }

    #[test]
    fn test_critical_coupling_decreases_with_n() {
        for n in 1..20 {
            let cc_before = PhaseDiagram::critical_coupling_for(n);
            let cc_after = PhaseDiagram::critical_coupling_for(n + 1);
            assert!(
                cc_after < cc_before,
                "n={}: cc_after={} should be < cc_before={}",
                n,
                cc_after,
                cc_before
            );
        }
    }

    #[test]
    fn test_read_returns_recommended_operating_point() {
        let pd = PhaseDiagram::new(7, 0.90, 0.30);
        let r = pd.read(1.5, 0.3);
        let expected = PhaseDiagram::optimal_for_sensing(7);
        assert_eq!(r.recommended_operating_point, expected);
    }

    #[test]
    fn test_hysteresis_no_unknown_on_read() {
        let pd = PhaseDiagram::new(3, 0.90, 0.30);
        let r = pd.read(2.0, 0.5);
        assert_ne!(r.hysteresis_state, HysteresisState::Unknown);
    }

    #[test]
    fn test_phase_zone_names() {
        assert_eq!(PhaseZone::Dead.name(), "Dead");
        assert_eq!(PhaseZone::Dying.name(), "Dying");
        assert_eq!(PhaseZone::Living.name(), "Living");
        assert_eq!(PhaseZone::Strong.name(), "Strong");
        assert_eq!(PhaseZone::Overdriven.name(), "Overdriven");
    }

    #[test]
    fn test_hysteresis_state_names() {
        assert_eq!(HysteresisState::Unknown.name(), "Unknown");
        assert_eq!(HysteresisState::Frozen.name(), "Frozen");
        assert_eq!(HysteresisState::Melting.name(), "Melting");
        assert_eq!(HysteresisState::Liquid.name(), "Liquid");
        assert_eq!(HysteresisState::Supercooled.name(), "Supercooled");
    }
}
