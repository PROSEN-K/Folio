export interface PersonPrototype {
  personId: number;
  name: string;
  centroid: number[];
}

export interface FaceMatchResult {
  personId: number;
  name: string;
  confidence: number;
}

/**
 * Cosine similarity between two equal-length face embedding vectors, clamped to [-1, 1].
 */
export function cosineSimilarity(a: number[], b: number[]): number {
  if (a.length === 0 || a.length !== b.length) return 0;
  let dot = 0;
  let magA = 0;
  let magB = 0;
  for (let i = 0; i < a.length; i++) {
    dot += a[i] * b[i];
    magA += a[i] * a[i];
    magB += b[i] * b[i];
  }
  const denom = Math.sqrt(magA) * Math.sqrt(magB);
  if (denom === 0) return 0;
  return Math.max(-1, Math.min(1, dot / denom));
}

/**
 * Compute L2-normalized centroid vector across all confirmed embeddings for a person.
 */
export function computeCentroid(vectors: number[][]): number[] {
  if (vectors.length === 0) return [];
  const dim = vectors[0].length;
  const sum = new Array<number>(dim).fill(0);
  let validCount = 0;

  for (const v of vectors) {
    if (v.length !== dim) continue;
    validCount++;
    for (let i = 0; i < dim; i++) sum[i] += v[i];
  }
  if (validCount === 0) return [];

  let norm = 0;
  for (let i = 0; i < dim; i++) {
    sum[i] /= validCount;
    norm += sum[i] * sum[i];
  }
  const mag = Math.sqrt(norm);
  if (mag === 0) return sum;
  return sum.map((val) => val / mag);
}

/**
 * Offline face recognition: match an embedding against known people centroids above threshold.
 */
export function matchFaceToPeople(
  embedding: number[],
  prototypes: PersonPrototype[],
  threshold = 0.62
): FaceMatchResult | null {
  let best: FaceMatchResult | null = null;
  for (const proto of prototypes) {
    const score = cosineSimilarity(embedding, proto.centroid);
    if (score >= threshold && (!best || score > best.confidence)) {
      best = {
        personId: proto.personId,
        name: proto.name,
        confidence: score,
      };
    }
  }
  return best;
}
