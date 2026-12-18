use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DbErr, FromQueryResult, Statement, Value,
};
use std::collections::{BTreeMap, HashMap};

use crate::models::plot::{
    CyclePlotPoint, CyclePlotRequest, CyclePlotResponse, CycleRegimenItem, CycleSummary, DoseEvent,
    PlotPoint, PlotQueryParams, PlotResponse, PlotSummary, RegimenSeriesInfo,
};

#[derive(Debug, Clone, FromQueryResult)]
struct PlotFormulationRow {
    id: i64,
    compound_name: String,
    formulation_name: Option<String>,
    half_life_days: Option<f64>,
    cmax: Option<f64>,
    tmax: Option<f64>,
    bioavailability: Option<f64>,
    model_name: Option<String>,
}

pub async fn simulate_plot(
    db: &DatabaseConnection,
    locale: &str,
    formulation_id: i64,
    params: PlotQueryParams,
) -> Result<Option<PlotResponse>, DbErr> {
    let f_opt = get_formulation_row(db, locale, formulation_id).await?;
    let Some(f) = f_opt else {
        return Ok(None);
    };

    let dose = params.dose.unwrap_or(100.0).max(0.1);
    let interval = params.interval.unwrap_or(7.0).max(0.0);
    let duration = params.days.unwrap_or(28.0).clamp(1.0, 365.0);
    let step_days = (params.step_hours.unwrap_or(4.0).clamp(0.5, 24.0)) / 24.0;

    let half_life = f.half_life_days.unwrap_or(1.0).max(0.01);
    let ke = (2.0f64).ln() / half_life;
    let bio = f.bioavailability.unwrap_or(1.0).clamp(0.01, 1.0);

    let is_advanced = f
        .model_name
        .as_deref()
        .map(|m| m.contains("Advanced"))
        .unwrap_or(false);

    let ka = if is_advanced {
        if let Some(tmax) = f.tmax {
            if tmax > 0.001 {
                solve_ka(ke, tmax)
            } else {
                ke * 10.0
            }
        } else {
            ke * 4.0
        }
    } else {
        ke * 100.0
    };

    let scale = if let Some(ref_cmax) = f.cmax {
        if ref_cmax > 0.0 {
            let tmax = f.tmax.unwrap_or_else(|| (ka / ke).ln() / (ka - ke));
            let unit_curve_at_tmax = bateman_single(tmax, ka, ke);
            if unit_curve_at_tmax > 1e-6 {
                (ref_cmax / 100.0) / unit_curve_at_tmax
            } else {
                1.0
            }
        } else {
            1.0
        }
    } else {
        1.0
    };

    let mut dose_times = Vec::new();
    if interval <= 0.0 {
        dose_times.push(0.0);
    } else {
        let mut t = 0.0;
        while t <= duration {
            dose_times.push(t);
            t += interval;
        }
    }

    let mut points = Vec::new();
    let num_steps = ((duration / step_days).ceil() as usize) + 1;

    let mut peak_concentration = 0.0f64;
    let mut trough_concentration = f64::MAX;
    let mut sum_conc = 0.0f64;

    for i in 0..num_steps {
        let t = (i as f64 * step_days).min(duration);

        let is_dose_step = dose_times
            .iter()
            .any(|&dt| (dt - t).abs() < step_days / 2.0 || (i == 0 && dt == 0.0));
        let dose_amt = if is_dose_step { Some(dose) } else { None };

        let mut conc = 0.0f64;
        for &dt in &dose_times {
            if t >= dt {
                let dt_diff = t - dt;
                let single_val = bateman_single(dt_diff, ka, ke);
                conc += dose * bio * scale * single_val;
            }
        }

        peak_concentration = peak_concentration.max(conc);
        if t > interval && conc > 0.0 {
            trough_concentration = trough_concentration.min(conc);
        }
        sum_conc += conc;

        points.push(PlotPoint {
            time_days: (t * 1000.0).round() / 1000.0,
            concentration: (conc * 10000.0).round() / 10000.0,
            dose_administered: dose_amt,
        });
    }

    let avg_conc = if num_steps > 0 {
        sum_conc / num_steps as f64
    } else {
        0.0
    };

    let trough = if trough_concentration == f64::MAX {
        0.0
    } else {
        trough_concentration
    };

    let accumulation_ratio = if interval > 0.0 {
        let factor = (-ke * interval).exp();
        if (1.0 - factor).abs() > 1e-4 {
            1.0 / (1.0 - factor)
        } else {
            1.0
        }
    } else {
        1.0
    };

    Ok(Some(PlotResponse {
        formulation_id: f.id,
        compound_name: f.compound_name,
        formulation_name: f.formulation_name,
        model: f.model_name,
        half_life_days: f.half_life_days,
        cmax_reference: f.cmax,
        tmax_reference: f.tmax,
        bioavailability: f.bioavailability,
        dose_mg: dose,
        interval_days: interval,
        duration_days: duration,
        points,
        summary: PlotSummary {
            peak_concentration: (peak_concentration * 100.0).round() / 100.0,
            trough_concentration: (trough * 100.0).round() / 100.0,
            average_concentration: (avg_conc * 100.0).round() / 100.0,
            accumulation_ratio: (accumulation_ratio * 100.0).round() / 100.0,
        },
    }))
}

// ---------------------------------------------------------------------------
// Multi-compound Cycle Simulation (Option B)
// ---------------------------------------------------------------------------

struct ResolvedRegimen {
    label: String,
    compound_name: String,
    formulation_name: Option<String>,
    model: Option<String>,
    half_life_days: f64,
    bioavailability: f64,
    ka: f64,
    ke: f64,
    scale: f64,
    doses: Vec<DoseEvent>,
}

pub async fn simulate_cycle(
    db: &DatabaseConnection,
    locale: &str,
    req: CyclePlotRequest,
) -> Result<CyclePlotResponse, DbErr> {
    if req.regimens.is_empty() {
        return Err(DbErr::Custom(
            "At least one regimen item is required".into(),
        ));
    }

    // 1. Resolve each regimen item, fetching each distinct formulation once.
    let formulation_ids = req
        .regimens
        .iter()
        .filter_map(|item| item.formulation_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let formulations = get_formulation_rows(db, locale, &formulation_ids).await?;

    let mut resolved = Vec::new();
    let mut max_end_day = 0.0f64;

    for (idx, item) in req.regimens.iter().enumerate() {
        let r = resolve_regimen_item(idx, item, &formulations)?;
        for d in &r.doses {
            max_end_day = max_end_day.max(d.day + (r.half_life_days * 4.0));
        }
        resolved.push(r);
    }

    // 2. Determine duration and step
    let duration = req
        .duration_days
        .unwrap_or_else(|| max_end_day.max(28.0))
        .clamp(1.0, 365.0);

    let step_hours = req.step_hours.unwrap_or(6.0).clamp(0.5, 24.0);
    let step_days = step_hours / 24.0;
    let num_steps = ((duration / step_days).ceil() as usize) + 1;

    // 3. Track metrics per regimen
    let num_regimens = resolved.len();
    let mut regimen_peaks = vec![0.0f64; num_regimens];
    let mut regimen_troughs = vec![f64::MAX; num_regimens];
    let mut regimen_sums = vec![0.0f64; num_regimens];

    let mut peak_total = 0.0f64;
    let mut sum_total = 0.0f64;
    let mut timeline = Vec::with_capacity(num_steps);

    // 4. Generate synchronized timeline
    for i in 0..num_steps {
        let t = (i as f64 * step_days).min(duration);

        let mut step_concentrations = BTreeMap::new();
        let mut step_doses = BTreeMap::new();
        let mut step_total_conc = 0.0f64;

        for (r_idx, reg) in resolved.iter().enumerate() {
            // Check if dose was given near this step
            let dose_here: f64 = reg
                .doses
                .iter()
                .filter(|d| (d.day - t).abs() < (step_days / 2.0) || (i == 0 && d.day == 0.0))
                .map(|d| d.dose_mg)
                .sum();

            if dose_here > 0.0 {
                step_doses.insert(reg.label.clone(), dose_here);
            }

            // Calculate concentration for this regimen
            let mut c = 0.0f64;
            for d in &reg.doses {
                if t >= d.day {
                    let dt = t - d.day;
                    let single = bateman_single(dt, reg.ka, reg.ke);
                    c += d.dose_mg * reg.bioavailability * reg.scale * single;
                }
            }

            regimen_peaks[r_idx] = regimen_peaks[r_idx].max(c);
            if t > 7.0 && c > 0.0 {
                regimen_troughs[r_idx] = regimen_troughs[r_idx].min(c);
            }
            regimen_sums[r_idx] += c;

            step_concentrations.insert(reg.label.clone(), (c * 1000.0).round() / 1000.0);
            step_total_conc += c;
        }

        peak_total = peak_total.max(step_total_conc);
        sum_total += step_total_conc;

        timeline.push(CyclePlotPoint {
            time_days: (t * 1000.0).round() / 1000.0,
            concentrations: step_concentrations,
            total_concentration: (step_total_conc * 1000.0).round() / 1000.0,
            doses: step_doses,
        });
    }

    // 5. Build per-series info
    let mut total_administered = 0.0f64;
    let mut total_injections_count = 0usize;
    let mut series = Vec::new();

    for (r_idx, reg) in resolved.iter().enumerate() {
        let tot_dose: f64 = reg.doses.iter().map(|d| d.dose_mg).sum();
        let inj_count = reg.doses.len();
        total_administered += tot_dose;
        total_injections_count += inj_count;

        let avg = if num_steps > 0 {
            regimen_sums[r_idx] / num_steps as f64
        } else {
            0.0
        };

        let trough = if regimen_troughs[r_idx] == f64::MAX {
            0.0
        } else {
            regimen_troughs[r_idx]
        };

        let accum = if reg.doses.len() > 1 {
            let avg_interval = duration / reg.doses.len() as f64;
            let factor = (-reg.ke * avg_interval).exp();
            if (1.0 - factor).abs() > 1e-4 {
                1.0 / (1.0 - factor)
            } else {
                1.0
            }
        } else {
            1.0
        };

        series.push(RegimenSeriesInfo {
            index: r_idx,
            label: reg.label.clone(),
            compound_name: reg.compound_name.clone(),
            formulation_name: reg.formulation_name.clone(),
            model: reg.model.clone(),
            half_life_days: reg.half_life_days,
            total_dose_mg: (tot_dose * 100.0).round() / 100.0,
            injections_count: inj_count,
            summary: PlotSummary {
                peak_concentration: (regimen_peaks[r_idx] * 100.0).round() / 100.0,
                trough_concentration: (trough * 100.0).round() / 100.0,
                average_concentration: (avg * 100.0).round() / 100.0,
                accumulation_ratio: (accum * 100.0).round() / 100.0,
            },
        });
    }

    let avg_total = if num_steps > 0 {
        sum_total / num_steps as f64
    } else {
        0.0
    };

    Ok(CyclePlotResponse {
        duration_days: duration,
        step_hours,
        timeline,
        series,
        cycle_summary: CycleSummary {
            peak_total_concentration: (peak_total * 100.0).round() / 100.0,
            average_total_concentration: (avg_total * 100.0).round() / 100.0,
            total_administered_mg: (total_administered * 100.0).round() / 100.0,
            total_injections: total_injections_count,
        },
    })
}

fn resolve_regimen_item(
    index: usize,
    item: &CycleRegimenItem,
    formulations: &HashMap<i64, PlotFormulationRow>,
) -> Result<ResolvedRegimen, DbErr> {
    let base_row = if let Some(fid) = item.formulation_id {
        formulations
            .get(&fid)
            .cloned()
            .ok_or_else(|| DbErr::RecordNotFound(format!("Formulation {fid} not found")))?
    } else {
        PlotFormulationRow {
            id: 0,
            compound_name: "Custom Compound".to_string(),
            formulation_name: None,
            half_life_days: Some(3.0),
            cmax: None,
            tmax: None,
            bioavailability: Some(1.0),
            model_name: Some("Advanced".to_string()),
        }
    };

    let overrides = item.parameter_overrides.as_ref();

    let half_life = overrides
        .and_then(|o| o.half_life_days)
        .or(base_row.half_life_days)
        .unwrap_or(1.0)
        .max(0.01);

    let bio = overrides
        .and_then(|o| o.bioavailability)
        .or(base_row.bioavailability)
        .unwrap_or(1.0)
        .clamp(0.01, 1.0);

    let cmax = overrides.and_then(|o| o.cmax).or(base_row.cmax);
    let tmax = overrides.and_then(|o| o.tmax).or(base_row.tmax);
    let model = overrides
        .and_then(|o| o.model.clone())
        .or(base_row.model_name.clone());

    let ke = (2.0f64).ln() / half_life;
    let is_advanced = model
        .as_deref()
        .map(|m| m.contains("Advanced"))
        .unwrap_or(true);

    let ka = if is_advanced {
        if let Some(t_m) = tmax {
            if t_m > 0.001 {
                solve_ka(ke, t_m)
            } else {
                ke * 10.0
            }
        } else {
            ke * 4.0
        }
    } else {
        ke * 100.0
    };

    let scale = if let Some(ref_cmax) = cmax {
        if ref_cmax > 0.0 {
            let t_peak = tmax.unwrap_or_else(|| (ka / ke).ln() / (ka - ke));
            let unit_curve = bateman_single(t_peak, ka, ke);
            if unit_curve > 1e-6 {
                (ref_cmax / 100.0) / unit_curve
            } else {
                1.0
            }
        } else {
            1.0
        }
    } else {
        1.0
    };

    // Label
    let label = item.label.clone().unwrap_or_else(|| {
        if let Some(ref fname) = base_row.formulation_name {
            format!("{} {}", base_row.compound_name, fname)
        } else {
            format!("{} #{}", base_row.compound_name, index + 1)
        }
    });

    // Doses
    let mut doses = Vec::new();
    if let Some(ref spec) = item.specific_doses {
        for d in spec {
            if d.dose_mg > 0.0 && d.day >= 0.0 {
                doses.push(DoseEvent {
                    day: d.day,
                    dose_mg: d.dose_mg,
                });
            }
        }
    } else {
        let dose = item.dose_mg.unwrap_or(100.0).max(0.1);
        let interval = item.interval_days.unwrap_or(7.0).max(0.0);
        let start = item.start_day.unwrap_or(0.0).max(0.0);
        let end = item.end_day.unwrap_or(70.0).max(start);

        if interval <= 0.0 {
            doses.push(DoseEvent {
                day: start,
                dose_mg: dose,
            });
        } else {
            let mut t = start;
            while t <= end {
                doses.push(DoseEvent {
                    day: t,
                    dose_mg: dose,
                });
                t += interval;
            }
        }
    }

    doses.sort_by(|a, b| {
        a.day
            .partial_cmp(&b.day)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    Ok(ResolvedRegimen {
        label,
        compound_name: base_row.compound_name,
        formulation_name: base_row.formulation_name,
        model,
        half_life_days: half_life,
        bioavailability: bio,
        ka,
        ke,
        scale,
        doses,
    })
}

async fn get_formulation_row(
    db: &DatabaseConnection,
    locale: &str,
    formulation_id: i64,
) -> Result<Option<PlotFormulationRow>, DbErr> {
    Ok(get_formulation_rows(db, locale, &[formulation_id])
        .await?
        .remove(&formulation_id))
}

async fn get_formulation_rows(
    db: &DatabaseConnection,
    locale: &str,
    formulation_ids: &[i64],
) -> Result<HashMap<i64, PlotFormulationRow>, DbErr> {
    let mut rows = HashMap::new();
    if formulation_ids.is_empty() {
        return Ok(rows);
    }

    let placeholders = (2..=formulation_ids.len() + 1)
        .map(|index| format!("${index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut values = Vec::with_capacity(formulation_ids.len() + 1);
    values.push(Value::from(locale));
    values.extend(formulation_ids.iter().map(|id| Value::from(*id)));

    let sql = format!(
        "SELECT
            f.id,
            COALESCE(
                (
                    SELECT cl.name
                    FROM compound_locales cl
                    WHERE cl.compound_id = c.id
                    ORDER BY CASE WHEN cl.locale = $1 THEN 0 ELSE 1 END, cl.id ASC
                    LIMIT 1
                ),
                c.slug
            ) AS compound_name,
            COALESCE(
                (
                    SELECT fl.name
                    FROM formulation_locales fl
                    WHERE fl.formulation_id = f.id
                    ORDER BY CASE WHEN fl.locale = $1 THEN 0 ELSE 1 END, fl.id ASC
                    LIMIT 1
                ),
                f.name
            ) AS formulation_name,
            f.half_life_days,
            f.c_max AS cmax,
            f.tmax,
            f.bioavailability,
            f.model_name
        FROM formulations f
        JOIN compounds c ON c.id = f.compound_id
        WHERE f.id IN ({placeholders})"
    );

    for row in db
        .query_all_raw(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            sql,
            values,
        ))
        .await?
    {
        let row = PlotFormulationRow::from_query_result(&row, "")?;
        rows.insert(row.id, row);
    }

    Ok(rows)
}

fn bateman_single(t: f64, ka: f64, ke: f64) -> f64 {
    if (ka - ke).abs() < 1e-6 {
        t * (-ke * t).exp() * ka
    } else {
        let diff = (-ke * t).exp() - (-ka * t).exp();
        diff.max(0.0)
    }
}

fn solve_ka(ke: f64, tmax: f64) -> f64 {
    let mut ka = ke * 2.0;
    for _ in 0..40 {
        if ka <= ke {
            ka = ke + 0.01;
        }
        let diff = ka - ke;
        let f = (ka / ke).ln() / diff - tmax;
        if f.abs() < 1e-5 {
            break;
        }
        let delta = 1e-4;
        let f_plus = ((ka + delta) / ke).ln() / (ka + delta - ke) - tmax;
        let df = (f_plus - f) / delta;
        if df.abs() < 1e-9 {
            break;
        }
        ka -= f / df;
    }
    ka.max(ke + 0.01)
}
