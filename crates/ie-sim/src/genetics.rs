//! Genomes, inheritance, mutation and trait expression (docs/05 §5, docs/04 §1).

use ie_content::{ContentDb, Expression, GeneDef, GeneInit};
use ie_types::rng::Rng;

use crate::dist::{chance, normal, to_permille};

/// Expressed value of one gene (0..=1000).
#[must_use]
pub fn express(gene: &GeneDef, pair: (u16, u16)) -> u16 {
    let (a, b) = pair;
    match gene.expression {
        Expression::Additive => u16::try_from((u32::from(a) + u32::from(b)) / 2).unwrap_or(1000),
        Expression::DominantHigh => a.max(b),
        Expression::DominantLow => a.min(b),
        Expression::RecessiveThreshold => {
            if a >= gene.threshold && b >= gene.threshold {
                1000
            } else {
                0
            }
        }
    }
}

/// True if any recessive-threshold gene is fully expressed (a hereditary condition).
#[must_use]
pub fn has_condition(content: &ContentDb, genome: &[(u16, u16)]) -> bool {
    content.genes.iter().zip(genome).any(|(g, pair)| {
        g.expression == Expression::RecessiveThreshold && express(g, *pair) == 1000
    })
}

fn draw_allele(init: &GeneInit, rng: &mut impl Rng) -> u16 {
    match *init {
        GeneInit::Normal { mean, sd } => to_permille(normal(rng, mean, sd)),
        GeneInit::Bernoulli { p, high, low } => {
            if chance(rng, p) {
                high
            } else {
                low
            }
        }
    }
}

/// A founder's genome, drawn from the pack's init distributions.
pub fn founder_genome(content: &ContentDb, rng: &mut impl Rng) -> Vec<(u16, u16)> {
    content
        .genes
        .iter()
        .map(|g| (draw_allele(&g.init, rng), draw_allele(&g.init, rng)))
        .collect()
}

fn inherit_allele(gene: &GeneDef, parent: (u16, u16), rng: &mut impl Rng) -> u16 {
    let picked = if rng.next_u64() & 1 == 0 {
        parent.0
    } else {
        parent.1
    };
    if chance(rng, gene.mutation_rate) {
        to_permille(f64::from(picked) + normal(rng, 0.0, gene.mutation_sd))
    } else {
        picked
    }
}

/// A child's genome: one allele from each parent per gene (independent genes), with mutation.
pub fn inherit_genome(
    content: &ContentDb,
    mother: &[(u16, u16)],
    father: Option<&[(u16, u16)]>,
    rng: &mut impl Rng,
) -> Vec<(u16, u16)> {
    content
        .genes
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let from_mother = inherit_allele(g, mother.get(i).copied().unwrap_or((500, 500)), rng);
            let from_father = match father {
                Some(f) => inherit_allele(g, f.get(i).copied().unwrap_or((500, 500)), rng),
                // Unknown father: draw from the founder distribution.
                None => draw_allele(&g.init, rng),
            };
            (from_mother, from_father)
        })
        .collect()
}

/// Expressed traits: genetic part weighted by heritability plus the upbringing part
/// (mean of the parents' traits) plus noise, clamped to 0..=1000.
pub fn express_traits(
    content: &ContentDb,
    genome: &[(u16, u16)],
    parent_traits: &[&[u16]],
    rng: &mut impl Rng,
) -> Vec<u16> {
    content
        .traits
        .iter()
        .enumerate()
        .map(|(ti, t)| {
            let (mut sum, mut weights) = (0.0, 0.0);
            for &(gi, w) in &t.genes {
                if let (Some(g), Some(pair)) = (content.genes.get(gi), genome.get(gi)) {
                    sum += w * f64::from(express(g, *pair));
                    weights += w;
                }
            }
            let genetic = if weights > 0.0 { sum / weights } else { 500.0 };
            let known: Vec<f64> = parent_traits
                .iter()
                .filter_map(|p| p.get(ti))
                .map(|v| f64::from(*v))
                .collect();
            let upbringing = if known.is_empty() {
                500.0
            } else {
                known.iter().sum::<f64>() / known.len() as f64
            };
            let noise = normal(rng, 0.0, content.genetics.trait_noise_sd);
            to_permille(t.heritability * genetic + (1.0 - t.heritability) * upbringing + noise)
        })
        .collect()
}
