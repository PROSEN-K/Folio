import test from 'node:test';
import assert from 'node:assert/strict';
import { computeVirtualGrid } from './virtualGrid';
import { clusterGeoPoints } from './geoCluster';
import { computeCentroid, cosineSimilarity, matchFaceToPeople } from './faceMath';
import { buildSlideshowOrder, formatDuration, formatFileSize, getNextSlidePosition } from './slideshow';

test('virtual grid slices 50,000 items to a tiny visible DOM window', () => {
  const metrics = computeVirtualGrid({
    containerWidth: 1120,
    containerHeight: 800,
    scrollTop: 50000,
    itemCount: 50000,
    targetThumbSize: 180,
    gap: 8,
    overscanRows: 2,
  });

  assert.equal(metrics.columns, 6);
  assert.equal(metrics.rowCount, Math.ceil(50000 / 6));
  assert.ok(metrics.totalHeight > 1_000_000);
  const renderedCount = metrics.endIndex - metrics.startIndex + 1;
  assert.ok(renderedCount > 0 && renderedCount <= 72, `expected <= 72 visible items, got ${renderedCount}`);
});

test('virtual grid handles empty library gracefully', () => {
  const metrics = computeVirtualGrid({
    containerWidth: 1000,
    containerHeight: 700,
    scrollTop: 0,
    itemCount: 0,
    targetThumbSize: 200,
    gap: 8,
  });
  assert.equal(metrics.rowCount, 0);
  assert.equal(metrics.totalHeight, 0);
  assert.equal(metrics.endIndex, -1);
});

test('geo clustering merges nearby Rome points at low zoom and separates them at high zoom', () => {
  const pts = [
    { id: 1, lat: 41.8897, lon: 12.4694, thumb_url: '/t1.jpg', location_name: 'Trastevere' },
    { id: 2, lat: 41.8955, lon: 12.4728, thumb_url: '/t2.jpg', location_name: 'Campo de Fiori' },
    { id: 3, lat: 35.0156, lon: 135.6762, thumb_url: '/t3.jpg', location_name: 'Kyoto' },
  ];

  const worldClusters = clusterGeoPoints(pts, 3);
  assert.equal(worldClusters.length, 2);
  assert.equal(worldClusters[0].count, 2);
  assert.deepEqual(worldClusters[0].mediaIds.sort(), [1, 2]);

  const streetClusters = clusterGeoPoints(pts, 16);
  assert.equal(streetClusters.length, 3);
});

test('offline face recognition matches embeddings above confidence threshold', () => {
  const elenaA = [0.62, -0.31, 0.44, 0.18];
  const elenaB = [0.60, -0.29, 0.46, 0.21];
  const marco = [-0.41, 0.56, -0.22, 0.48];

  const centroid = computeCentroid([elenaA, elenaB]);
  assert.ok(cosineSimilarity(centroid, elenaA) > 0.99);

  const match = matchFaceToPeople(
    [0.59, -0.30, 0.45, 0.20],
    [
      { personId: 1, name: 'Elena', centroid },
      { personId: 2, name: 'Marco', centroid: computeCentroid([marco]) },
    ],
    0.75
  );
  assert.ok(match !== null);
  assert.equal(match.personId, 1);
  assert.ok(match.confidence > 0.95);

  const noMatch = matchFaceToPeople([0, 0, 0, 1], [{ personId: 1, name: 'Elena', centroid }], 0.8);
  assert.equal(noMatch, null);
});

test('slideshow ordering supports sequential start offset and deterministic shuffle', () => {
  assert.deepEqual(buildSlideshowOrder(5, false, 2), [2, 3, 4, 0, 1]);
  assert.equal(getNextSlidePosition(4, 5, 1), 0);
  assert.equal(getNextSlidePosition(0, 5, -1), 4);

  let seed = 0.25;
  const shuffled = buildSlideshowOrder(6, true, 0, () => {
    seed = (seed * 9301 + 49297) % 233280;
    return seed / 233280;
  });
  assert.equal(shuffled.length, 6);
  assert.deepEqual([...shuffled].sort((a, b) => a - b), [0, 1, 2, 3, 4, 5]);
  assert.equal(formatDuration(125), '2:05');
  assert.equal(formatFileSize(1536), '2 KB');
});
