use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use utoipa::ToSchema;

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PlotQueryParams {
    pub dose: Option<f64>,
    pub interval: Option<f64>,
    pub days: Option<f64>,
    pub step_hours: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlotPoint {
    pub time_days: f64,
    pub concentration: f64,
    pub dose_administered: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlotSummary {
    pub peak_concentration: f64,
    pub trough_concentration: f64,
    pub average_concentration: f64,
    pub accumulation_ratio: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlotResponse {
    pub formulation_id: i64,
    pub compound_name: String,
    pub formulation_name: Option<String>,
    pub model: Option<String>,
    pub half_life_days: Option<f64>,
    pub cmax_reference: Option<f64>,
    pub tmax_reference: Option<f64>,
    pub bioavailability: Option<f64>,
    pub dose_mg: f64,
    pub interval_days: f64,
    pub duration_days: f64,
    pub points: Vec<PlotPoint>,
    pub summary: PlotSummary,
}

// ---------------------------------------------------------------------------
// Multi-compound Cycle Simulation (Option B)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DoseEvent {
    /// Day in the cycle when this dose occurs (e.g. 0.0, 3.5, 7.0)
    pub day: f64,
    /// Dose administered in milligrams
    pub dose_mg: f64,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PharmacokineticOverrides {
    pub half_life_days: Option<f64>,
    pub cmax: Option<f64>,
    pub tmax: Option<f64>,
    pub bioavailability: Option<f64>,
    pub model: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CycleRegimenItem {
    /// Optional custom label (defaults to "Compound Name - Formulation Name")
    pub label: Option<String>,
    /// Formulation ID from the database (optional if overrides provide half-life)
    pub formulation_id: Option<i64>,
    /// Dose per administration in milligrams (used when generating recurring intervals)
    pub dose_mg: Option<f64>,
    /// Administration interval in days (e.g. 3.5 for twice weekly, 7.0 for weekly, 1.0 for daily; 0.0 for single dose)
    pub interval_days: Option<f64>,
    /// Start day in the cycle (default 0.0)
    pub start_day: Option<f64>,
    /// End day in the cycle after which recurring administrations stop (default: duration_days)
    pub end_day: Option<f64>,
    /// Optional specific dose events (e.g. for front-loading or custom injection days: [{"day": 0, "dose_mg": 500}])
    pub specific_doses: Option<Vec<DoseEvent>>,
    /// Optional overrides for pharmacokinetic parameters
    pub parameter_overrides: Option<PharmacokineticOverrides>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CyclePlotRequest {
    /// Overall simulation duration in days (default: auto-detected from regimens or 84.0 / 12 weeks)
    pub duration_days: Option<f64>,
    /// Time step in hours between data points (default 6.0 hours, min 0.5, max 24.0)
    pub step_hours: Option<f64>,
    /// List of compound regimens in the cycle
    pub regimens: Vec<CycleRegimenItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CyclePlotPoint {
    pub time_days: f64,
    /// Concentration per regimen series (keyed by label)
    pub concentrations: BTreeMap<String, f64>,
    /// Total aggregate concentration across all compounds
    pub total_concentration: f64,
    /// Doses administered at or near this step (keyed by label)
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub doses: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RegimenSeriesInfo {
    pub index: usize,
    pub label: String,
    pub compound_name: String,
    pub formulation_name: Option<String>,
    pub model: Option<String>,
    pub half_life_days: f64,
    pub total_dose_mg: f64,
    pub injections_count: usize,
    pub summary: PlotSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CycleSummary {
    pub peak_total_concentration: f64,
    pub average_total_concentration: f64,
    pub total_administered_mg: f64,
    pub total_injections: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CyclePlotResponse {
    pub duration_days: f64,
    pub step_hours: f64,
    pub timeline: Vec<CyclePlotPoint>,
    pub series: Vec<RegimenSeriesInfo>,
    pub cycle_summary: CycleSummary,
}
