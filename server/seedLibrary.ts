import { execFileSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import type Database from 'better-sqlite3';
import { SAMPLE_LIBRARY_DIR, THUMB_DIR, rebuildTagFullPaths } from './db';

const ASSETS_DIR = path.resolve(process.cwd(), 'src/assets/images');

const SRC_IMAGES = {
  rome: path.join(ASSETS_DIR, 'photo_rome_trastevere_1796374565462.jpg'),
  kyoto: path.join(ASSETS_DIR, 'photo_kyoto_bamboo_1796374568578.jpg'),
  iceland: path.join(ASSETS_DIR, 'photo_iceland_glacier_1796374569756.jpg'),
  elena: path.join(ASSETS_DIR, 'photo_portrait_elena_1796374569103.jpg'),
  marco: path.join(ASSETS_DIR, 'photo_portrait_marco_1796374571391.jpg'),
  dinner: path.join(ASSETS_DIR, 'photo_dinner_friends_1796374571103.jpg'),
};

interface SeedMediaSpec {
  folderRel: string;
  filename: string;
  srcKey: keyof typeof SRC_IMAGES;
  format: 'JPG' | 'HEIC' | 'MP4';
  mediaType: 'photo' | 'video';
  cropFilter?: string;
  width: number;
  height: number;
  durationSec?: number;
  takenAt: string;
  cameraMake: string;
  cameraModel: string;
  lensModel: string;
  focalLength: string;
  aperture: string;
  shutterSpeed: string;
  iso: number;
  lat: number | null;
  lon: number | null;
  locationName: string | null;
  rating: number;
  tags: string[];
  faces?: {
    personName: string | null;
    suggestedPersonName?: string | null;
    status: 'confirmed' | 'suggested' | 'unassigned';
    confidence: number;
    x: number;
    y: number;
    w: number;
    h: number;
    source: 'xmp_mwg' | 'ms_photo' | 'local_onnx';
    embedding: number[];
  }[];
}

// Deterministic normalized 8D face embeddings for local cosine-similarity recognition
const EMBEDDINGS = {
  elena: [0.62, -0.31, 0.44, 0.18, -0.25, 0.39, 0.12, -0.24],
  elenaVar1: [0.60, -0.29, 0.46, 0.21, -0.22, 0.37, 0.15, -0.26],
  elenaVar2: [0.58, -0.34, 0.42, 0.16, -0.28, 0.41, 0.10, -0.22],
  marco: [-0.41, 0.56, -0.22, 0.48, 0.31, -0.19, 0.27, 0.19],
  marcoVar1: [-0.39, 0.58, -0.20, 0.45, 0.33, -0.17, 0.25, 0.21],
  sofia: [0.22, 0.48, 0.51, -0.35, -0.19, -0.42, 0.33, 0.12],
  sofiaVar1: [0.25, 0.46, 0.49, -0.33, -0.22, -0.40, 0.35, 0.10],
};

const SEED_SPECS: SeedMediaSpec[] = [
  // 2025-Italy / Rome
  {
    folderRel: '2025-Italy/Rome',
    filename: 'L1040812_Trastevere_Alley.jpg',
    srcKey: 'rome',
    format: 'JPG',
    mediaType: 'photo',
    width: 1400,
    height: 1050,
    takenAt: '2025-05-14T18:42:11',
    cameraMake: 'Leica',
    cameraModel: 'Leica Q3',
    lensModel: 'Summilux 28mm f/1.7 ASPH',
    focalLength: '28mm',
    aperture: 'f/2.8',
    shutterSpeed: '1/640s',
    iso: 100,
    lat: 41.8897,
    lon: 12.4694,
    locationName: 'Trastevere, Rome, Italy',
    rating: 5,
    tags: ['Travel > Italy > Rome', 'Architecture > Streets'],
  },
  {
    folderRel: '2025-Italy/Rome',
    filename: 'L1040819_Vespa_Doorway.jpg',
    srcKey: 'rome',
    format: 'JPG',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.52:ih*0.58:iw*0.18:ih*0.36',
    width: 728,
    height: 609,
    takenAt: '2025-05-14T18:49:03',
    cameraMake: 'Leica',
    cameraModel: 'Leica Q3',
    lensModel: 'Summilux 28mm f/1.7 ASPH',
    focalLength: '50mm',
    aperture: 'f/2.0',
    shutterSpeed: '1/500s',
    iso: 200,
    lat: 41.8902,
    lon: 12.4701,
    locationName: 'Via della Scala, Rome',
    rating: 4,
    tags: ['Travel > Italy > Rome', 'Architecture > Streets'],
  },
  {
    folderRel: '2025-Italy/Rome',
    filename: 'IMG_4418_Roman_Shutters.heic',
    srcKey: 'rome',
    format: 'HEIC',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.48:ih*0.56:iw*0.50:ih*0.04',
    width: 672,
    height: 588,
    takenAt: '2025-05-15T09:14:22',
    cameraMake: 'Apple',
    cameraModel: 'iPhone 16 Pro',
    lensModel: 'Main 24mm f/1.78',
    focalLength: '24mm',
    aperture: 'f/1.8',
    shutterSpeed: '1/1200s',
    iso: 64,
    lat: null,
    lon: null,
    locationName: null,
    rating: 3,
    tags: ['Travel > Italy > Rome'],
  },
  {
    folderRel: '2025-Italy/Rome',
    filename: 'L1040844_Elena_Cafe_Morning.jpg',
    srcKey: 'elena',
    format: 'JPG',
    mediaType: 'photo',
    width: 1050,
    height: 1400,
    takenAt: '2025-05-15T10:22:08',
    cameraMake: 'Leica',
    cameraModel: 'Leica Q3',
    lensModel: 'Summilux 28mm f/1.7 ASPH',
    focalLength: '35mm',
    aperture: 'f/1.7',
    shutterSpeed: '1/320s',
    iso: 250,
    lat: 41.8955,
    lon: 12.4728,
    locationName: 'Campo de Fiori, Rome',
    rating: 5,
    tags: ['Travel > Italy > Rome', 'People > Portraits'],
    faces: [
      {
        personName: 'Elena Conti',
        status: 'confirmed',
        confidence: 1.0,
        x: 0.37,
        y: 0.27,
        w: 0.26,
        h: 0.24,
        source: 'xmp_mwg',
        embedding: EMBEDDINGS.elena,
      },
    ],
  },
  {
    folderRel: '2025-Italy/Rome',
    filename: 'VID_20250514_Trastevere_Dusk.mp4',
    srcKey: 'rome',
    format: 'MP4',
    mediaType: 'video',
    width: 960,
    height: 540,
    durationSec: 4.0,
    takenAt: '2025-05-14T19:04:45',
    cameraMake: 'Apple',
    cameraModel: 'iPhone 16 Pro',
    lensModel: 'Main 24mm f/1.78',
    focalLength: '24mm',
    aperture: 'f/1.8',
    shutterSpeed: '1/60s',
    iso: 400,
    lat: 41.8892,
    lon: 12.4689,
    locationName: 'Trastevere, Rome, Italy',
    rating: 4,
    tags: ['Travel > Italy > Rome'],
  },

  // 2025-Italy / Tuscany
  {
    folderRel: '2025-Italy/Tuscany',
    filename: 'L1040912_Courtyard_Dinner.jpg',
    srcKey: 'dinner',
    format: 'JPG',
    mediaType: 'photo',
    width: 1400,
    height: 1050,
    takenAt: '2025-05-18T20:31:19',
    cameraMake: 'Leica',
    cameraModel: 'Leica Q3',
    lensModel: 'Summilux 28mm f/1.7 ASPH',
    focalLength: '28mm',
    aperture: 'f/2.0',
    shutterSpeed: '1/125s',
    iso: 1600,
    lat: 43.3188,
    lon: 11.3308,
    locationName: 'Siena, Tuscany, Italy',
    rating: 5,
    tags: ['Travel > Italy > Tuscany', 'Events > Dinner'],
    faces: [
      {
        personName: null,
        suggestedPersonName: 'Elena Conti',
        status: 'suggested',
        confidence: 0.91,
        x: 0.18,
        y: 0.37,
        w: 0.14,
        h: 0.19,
        source: 'local_onnx',
        embedding: EMBEDDINGS.elenaVar1,
      },
      {
        personName: null,
        suggestedPersonName: 'Marco Bellini',
        status: 'suggested',
        confidence: 0.88,
        x: 0.50,
        y: 0.35,
        w: 0.12,
        h: 0.18,
        source: 'local_onnx',
        embedding: EMBEDDINGS.marcoVar1,
      },
      {
        personName: 'Sofia Rossi',
        status: 'confirmed',
        confidence: 1.0,
        x: 0.72,
        y: 0.37,
        w: 0.14,
        h: 0.19,
        source: 'ms_photo',
        embedding: EMBEDDINGS.sofia,
      },
    ],
  },
  {
    folderRel: '2025-Italy/Tuscany',
    filename: 'L1040916_Candlelight_Pasta.jpg',
    srcKey: 'dinner',
    format: 'JPG',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.56:ih*0.54:iw*0.24:ih*0.44',
    width: 784,
    height: 567,
    takenAt: '2025-05-18T20:44:02',
    cameraMake: 'Leica',
    cameraModel: 'Leica Q3',
    lensModel: 'Summilux 28mm f/1.7 ASPH',
    focalLength: '50mm',
    aperture: 'f/1.7',
    shutterSpeed: '1/100s',
    iso: 1600,
    lat: 43.3194,
    lon: 11.3315,
    locationName: 'Val d Orcia, Tuscany',
    rating: 4,
    tags: ['Travel > Italy > Tuscany', 'Events > Dinner'],
  },
  {
    folderRel: '2025-Italy/Tuscany',
    filename: 'L1040921_Marco_Wine_Toast.jpg',
    srcKey: 'dinner',
    format: 'JPG',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.46:ih*0.58:iw*0.36:ih*0.24',
    width: 644,
    height: 609,
    takenAt: '2025-05-18T21:02:15',
    cameraMake: 'Leica',
    cameraModel: 'Leica Q3',
    lensModel: 'Summilux 28mm f/1.7 ASPH',
    focalLength: '50mm',
    aperture: 'f/2.0',
    shutterSpeed: '1/160s',
    iso: 2000,
    lat: null,
    lon: null,
    locationName: null,
    rating: 4,
    tags: ['Travel > Italy > Tuscany', 'Events > Dinner'],
    faces: [
      {
        personName: null,
        suggestedPersonName: 'Marco Bellini',
        status: 'suggested',
        confidence: 0.85,
        x: 0.28,
        y: 0.18,
        w: 0.28,
        h: 0.34,
        source: 'local_onnx',
        embedding: EMBEDDINGS.marcoVar1,
      },
    ],
  },
  {
    folderRel: '2025-Italy/Tuscany',
    filename: 'L1040928_Sofia_Evening_Laugh.jpg',
    srcKey: 'dinner',
    format: 'JPG',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.44:ih*0.58:iw*0.55:ih*0.28',
    width: 616,
    height: 609,
    takenAt: '2025-05-18T21:11:47',
    cameraMake: 'Leica',
    cameraModel: 'Leica Q3',
    lensModel: 'Summilux 28mm f/1.7 ASPH',
    focalLength: '50mm',
    aperture: 'f/2.0',
    shutterSpeed: '1/125s',
    iso: 2000,
    lat: 43.3186,
    lon: 11.3304,
    locationName: 'Siena, Tuscany, Italy',
    rating: 4,
    tags: ['Travel > Italy > Tuscany', 'People > Portraits'],
    faces: [
      {
        personName: null,
        suggestedPersonName: 'Sofia Rossi',
        status: 'suggested',
        confidence: 0.87,
        x: 0.36,
        y: 0.15,
        w: 0.34,
        h: 0.34,
        source: 'local_onnx',
        embedding: EMBEDDINGS.sofiaVar1,
      },
    ],
  },

  // 2025-Japan / Kyoto
  {
    folderRel: '2025-Japan/Kyoto',
    filename: 'DSCF3104_Arashiyama_Rain.jpg',
    srcKey: 'kyoto',
    format: 'JPG',
    mediaType: 'photo',
    width: 1400,
    height: 1050,
    takenAt: '2025-04-06T07:18:33',
    cameraMake: 'Fujifilm',
    cameraModel: 'X100VI',
    lensModel: 'Fujinon 23mm f/2',
    focalLength: '35mm',
    aperture: 'f/2.8',
    shutterSpeed: '1/250s',
    iso: 400,
    lat: 35.0156,
    lon: 135.6762,
    locationName: 'Arashiyama, Kyoto, Japan',
    rating: 5,
    tags: ['Travel > Japan > Kyoto', 'Architecture > Streets'],
  },
  {
    folderRel: '2025-Japan/Kyoto',
    filename: 'DSCF3109_Machiya_Lantern.jpg',
    srcKey: 'kyoto',
    format: 'JPG',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.44:ih*0.56:iw*0.08:ih*0.12',
    width: 616,
    height: 588,
    takenAt: '2025-04-06T07:24:10',
    cameraMake: 'Fujifilm',
    cameraModel: 'X100VI',
    lensModel: 'Fujinon 23mm f/2',
    focalLength: '50mm',
    aperture: 'f/2.0',
    shutterSpeed: '1/180s',
    iso: 500,
    lat: 35.0161,
    lon: 135.6758,
    locationName: 'Saga Toriimoto, Kyoto',
    rating: 4,
    tags: ['Travel > Japan > Kyoto'],
  },
  {
    folderRel: '2025-Japan/Kyoto',
    filename: 'DSCF3115_Umbrella_Pathway.jpg',
    srcKey: 'kyoto',
    format: 'JPG',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.46:ih*0.58:iw*0.36:ih*0.24',
    width: 644,
    height: 609,
    takenAt: '2025-04-06T07:31:55',
    cameraMake: 'Fujifilm',
    cameraModel: 'X100VI',
    lensModel: 'Fujinon 23mm f/2',
    focalLength: '50mm',
    aperture: 'f/2.8',
    shutterSpeed: '1/200s',
    iso: 640,
    lat: 35.0149,
    lon: 135.6771,
    locationName: 'Arashiyama, Kyoto, Japan',
    rating: 4,
    tags: ['Travel > Japan > Kyoto', 'Architecture > Streets'],
  },
  {
    folderRel: '2025-Japan/Kyoto',
    filename: 'IMG_3902_Moss_Stone_Steps.heic',
    srcKey: 'kyoto',
    format: 'HEIC',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.52:ih*0.48:iw*0.44:ih*0.50',
    width: 728,
    height: 504,
    takenAt: '2025-04-06T08:05:19',
    cameraMake: 'Apple',
    cameraModel: 'iPhone 16 Pro',
    lensModel: 'Main 24mm f/1.78',
    focalLength: '24mm',
    aperture: 'f/1.8',
    shutterSpeed: '1/320s',
    iso: 125,
    lat: null,
    lon: null,
    locationName: null,
    rating: 3,
    tags: ['Travel > Japan > Kyoto'],
  },
  {
    folderRel: '2025-Japan/Kyoto',
    filename: 'VID_20250406_Kyoto_Rain.mp4',
    srcKey: 'kyoto',
    format: 'MP4',
    mediaType: 'video',
    width: 960,
    height: 540,
    durationSec: 4.0,
    takenAt: '2025-04-06T07:45:00',
    cameraMake: 'Fujifilm',
    cameraModel: 'X100VI',
    lensModel: 'Fujinon 23mm f/2',
    focalLength: '35mm',
    aperture: 'f/2.8',
    shutterSpeed: '1/60s',
    iso: 800,
    lat: 35.0152,
    lon: 135.6766,
    locationName: 'Arashiyama, Kyoto, Japan',
    rating: 5,
    tags: ['Travel > Japan > Kyoto'],
  },

  // 2024-Iceland / Jokulsarlon
  {
    folderRel: '2024-Iceland/Jokulsarlon',
    filename: 'A7C_0921_Glacier_Lagoon_Twilight.jpg',
    srcKey: 'iceland',
    format: 'JPG',
    mediaType: 'photo',
    width: 1400,
    height: 787,
    takenAt: '2024-10-19T18:12:40',
    cameraMake: 'Sony',
    cameraModel: 'ILCE-7CM2',
    lensModel: 'FE 24mm f/1.4 GM',
    focalLength: '24mm',
    aperture: 'f/4.0',
    shutterSpeed: '1/60s',
    iso: 800,
    lat: 64.0784,
    lon: -16.2306,
    locationName: 'Jokulsarlon, Iceland',
    rating: 5,
    tags: ['Nature > Glaciers', 'Travel > Iceland'],
  },
  {
    folderRel: '2024-Iceland/Jokulsarlon',
    filename: 'A7C_0928_Diamond_Beach_Ice.jpg',
    srcKey: 'iceland',
    format: 'JPG',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.52:ih*0.58:iw*0.24:ih*0.40',
    width: 728,
    height: 456,
    takenAt: '2024-10-19T18:24:11',
    cameraMake: 'Sony',
    cameraModel: 'ILCE-7CM2',
    lensModel: 'FE 24mm f/1.4 GM',
    focalLength: '35mm',
    aperture: 'f/2.8',
    shutterSpeed: '1/80s',
    iso: 1000,
    lat: 64.0443,
    lon: -16.1777,
    locationName: 'Diamond Beach, Iceland',
    rating: 4,
    tags: ['Nature > Glaciers', 'Travel > Iceland'],
  },
  {
    folderRel: '2024-Iceland/Jokulsarlon',
    filename: 'A7C_0934_Misty_Ridge_BlueHour.jpg',
    srcKey: 'iceland',
    format: 'JPG',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.50:ih*0.54:iw*0.48:ih*0.18',
    width: 700,
    height: 425,
    takenAt: '2024-10-19T18:39:05',
    cameraMake: 'Sony',
    cameraModel: 'ILCE-7CM2',
    lensModel: 'FE 24mm f/1.4 GM',
    focalLength: '50mm',
    aperture: 'f/4.0',
    shutterSpeed: '1/40s',
    iso: 1600,
    lat: null,
    lon: null,
    locationName: null,
    rating: 3,
    tags: ['Nature > Glaciers', 'Travel > Iceland'],
  },
  {
    folderRel: '2024-Iceland/Jokulsarlon',
    filename: 'VID_20241019_Iceberg_Drift.mp4',
    srcKey: 'iceland',
    format: 'MP4',
    mediaType: 'video',
    width: 960,
    height: 540,
    durationSec: 4.0,
    takenAt: '2024-10-19T18:19:00',
    cameraMake: 'Sony',
    cameraModel: 'ILCE-7CM2',
    lensModel: 'FE 24mm f/1.4 GM',
    focalLength: '24mm',
    aperture: 'f/2.8',
    shutterSpeed: '1/50s',
    iso: 1250,
    lat: 64.0781,
    lon: -16.2298,
    locationName: 'Jokulsarlon, Iceland',
    rating: 5,
    tags: ['Nature > Glaciers', 'Travel > Iceland'],
  },

  // Portraits / Family
  {
    folderRel: 'Portraits/Family',
    filename: 'L1030512_Marco_Dolomites.jpg',
    srcKey: 'marco',
    format: 'JPG',
    mediaType: 'photo',
    width: 1050,
    height: 1400,
    takenAt: '2024-09-08T16:40:12',
    cameraMake: 'Leica',
    cameraModel: 'Leica Q3',
    lensModel: 'Summilux 28mm f/1.7 ASPH',
    focalLength: '50mm',
    aperture: 'f/2.0',
    shutterSpeed: '1/1000s',
    iso: 100,
    lat: 46.5405,
    lon: 12.1357,
    locationName: 'Cortina, Dolomites, Italy',
    rating: 5,
    tags: ['People > Portraits', 'Nature > Mountains', 'Travel > Italy > Dolomites'],
    faces: [
      {
        personName: 'Marco Bellini',
        status: 'confirmed',
        confidence: 1.0,
        x: 0.50,
        y: 0.27,
        w: 0.22,
        h: 0.23,
        source: 'xmp_mwg',
        embedding: EMBEDDINGS.marco,
      },
    ],
  },
  {
    folderRel: 'Portraits/Family',
    filename: 'L1030519_Marco_Closeup_Ridge.jpg',
    srcKey: 'marco',
    format: 'JPG',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.64:ih*0.58:iw*0.26:ih*0.16',
    width: 672,
    height: 812,
    takenAt: '2024-09-08T16:42:30',
    cameraMake: 'Leica',
    cameraModel: 'Leica Q3',
    lensModel: 'Summilux 28mm f/1.7 ASPH',
    focalLength: '75mm',
    aperture: 'f/2.0',
    shutterSpeed: '1/800s',
    iso: 100,
    lat: null,
    lon: null,
    locationName: null,
    rating: 4,
    tags: ['People > Portraits', 'Nature > Mountains'],
    faces: [
      {
        personName: null,
        suggestedPersonName: 'Marco Bellini',
        status: 'suggested',
        confidence: 0.93,
        x: 0.36,
        y: 0.20,
        w: 0.34,
        h: 0.36,
        source: 'local_onnx',
        embedding: EMBEDDINGS.marcoVar1,
      },
    ],
  },
  {
    folderRel: 'Portraits/Family',
    filename: 'L1040850_Elena_Window_Light.jpg',
    srcKey: 'elena',
    format: 'JPG',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.66:ih*0.58:iw*0.20:ih*0.18',
    width: 693,
    height: 812,
    takenAt: '2025-05-15T10:26:41',
    cameraMake: 'Leica',
    cameraModel: 'Leica Q3',
    lensModel: 'Summilux 28mm f/1.7 ASPH',
    focalLength: '50mm',
    aperture: 'f/1.7',
    shutterSpeed: '1/400s',
    iso: 200,
    lat: null,
    lon: null,
    locationName: null,
    rating: 4,
    tags: ['People > Portraits'],
    faces: [
      {
        personName: null,
        suggestedPersonName: 'Elena Conti',
        status: 'suggested',
        confidence: 0.94,
        x: 0.24,
        y: 0.16,
        w: 0.38,
        h: 0.38,
        source: 'local_onnx',
        embedding: EMBEDDINGS.elenaVar2,
      },
    ],
  },
  {
    folderRel: 'Portraits/Family',
    filename: 'IMG_4501_Elena_Tuscan_Table.heic',
    srcKey: 'dinner',
    format: 'HEIC',
    mediaType: 'photo',
    cropFilter: 'crop=iw*0.44:ih*0.58:iw*0.04:ih*0.26',
    width: 616,
    height: 609,
    takenAt: '2025-05-18T20:51:20',
    cameraMake: 'Apple',
    cameraModel: 'iPhone 16 Pro',
    lensModel: 'Main 24mm f/1.78',
    focalLength: '48mm',
    aperture: 'f/1.8',
    shutterSpeed: '1/60s',
    iso: 1250,
    lat: 43.3189,
    lon: 11.3311,
    locationName: 'Siena, Tuscany, Italy',
    rating: 4,
    tags: ['People > Portraits', 'Travel > Italy > Tuscany'],
    faces: [
      {
        personName: 'Elena Conti',
        status: 'confirmed',
        confidence: 1.0,
        x: 0.30,
        y: 0.19,
        w: 0.32,
        h: 0.32,
        source: 'xmp_mwg',
        embedding: EMBEDDINGS.elena,
      },
    ],
  },
];

function computeSha256(filePath: string): string {
  const hash = crypto.createHash('sha256');
  hash.update(fs.readFileSync(filePath));
  return hash.digest('hex');
}

function ensureFolderHierarchy(
  db: Database.Database,
  rootId: number,
  relPath: string
): number {
  const parts = relPath.split('/').filter(Boolean);
  let parentId: number | null = null;
  let currentPath = '';
  const selectStmt = db.prepare(`SELECT id FROM folders WHERE root_id = ? AND rel_path = ?`);
  const insertStmt = db.prepare(
    `INSERT INTO folders (root_id, rel_path, name, parent_id) VALUES (?, ?, ?, ?)`
  );

  // Ensure root folder node (rel_path = '')
  let rootFolder = selectStmt.get(rootId, '') as { id: number } | undefined;
  if (!rootFolder) {
    const rootRow = db.prepare(`SELECT label FROM watched_roots WHERE id = ?`).get(rootId) as {
      label: string;
    };
    const res = insertStmt.run(rootId, '', rootRow.label, null);
    parentId = Number(res.lastInsertRowid);
  } else {
    parentId = rootFolder.id;
  }

  for (const part of parts) {
    currentPath = currentPath ? `${currentPath}/${part}` : part;
    const existing = selectStmt.get(rootId, currentPath) as { id: number } | undefined;
    if (existing) {
      parentId = existing.id;
    } else {
      const res = insertStmt.run(rootId, currentPath, part, parentId);
      parentId = Number(res.lastInsertRowid);
    }
  }
  return parentId!;
}

function ensureTagPath(db: Database.Database, fullPath: string): number {
  const parts = fullPath
    .split('>')
    .map((p) => p.trim())
    .filter(Boolean);
  let parentId: number | null = null;
  let running = '';
  const find = db.prepare(`SELECT id FROM tags WHERE full_path = ?`);
  const ins = db.prepare(`INSERT INTO tags (name, parent_id, full_path) VALUES (?, ?, ?)`);

  for (const part of parts) {
    running = running ? `${running} > ${part}` : part;
    const existing = find.get(running) as { id: number } | undefined;
    if (existing) {
      parentId = existing.id;
    } else {
      const res = ins.run(part, parentId, running);
      parentId = Number(res.lastInsertRowid);
    }
  }
  return parentId!;
}

function ensurePerson(db: Database.Database, name: string, embedding?: number[]): number {
  const existing = db.prepare(`SELECT id FROM people WHERE name = ?`).get(name) as
    | { id: number }
    | undefined;
  if (existing) return existing.id;
  const res = db
    .prepare(`INSERT INTO people (name, embedding_json) VALUES (?, ?)`)
    .run(name, embedding ? JSON.stringify(embedding) : null);
  return Number(res.lastInsertRowid);
}

function generateMediaAssetOnDisk(spec: SeedMediaSpec, destPath: string): void {
  if (fs.existsSync(destPath)) return;
  fs.mkdirSync(path.dirname(destPath), { recursive: true });
  const srcPath = SRC_IMAGES[spec.srcKey];

  if (spec.mediaType === 'video') {
    // Generate a real, smooth 4-second H.264 MP4 clip with subtle Ken Burns zoom
    execFileSync(
      'ffmpeg',
      [
        '-y',
        '-loop',
        '1',
        '-i',
        srcPath,
        '-t',
        '4',
        '-vf',
        "scale=960:540:force_original_aspect_ratio=increase,crop=960:540,zoompan=z='min(zoom+0.0012,1.12)':d=100:x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':s=960x540:fps=25",
        '-c:v',
        'libx264',
        '-pix_fmt',
        'yuv420p',
        '-movflags',
        '+faststart',
        '-preset',
        'ultrafast',
        destPath,
      ],
      { stdio: 'ignore' }
    );
  } else if (spec.cropFilter) {
    // Generate real JPEG crop on disk (even for .heic extension we store JPEG-encoded previewable bytes so browsers render smoothly)
    execFileSync(
      'ffmpeg',
      [
        '-y',
        '-i',
        srcPath,
        '-vf',
        spec.cropFilter,
        '-q:v',
        '3',
        '-f',
        'mjpeg',
        destPath,
      ],
      { stdio: 'ignore' }
    );
  } else {
    fs.copyFileSync(srcPath, destPath);
  }
}

export function generateThumbnail(
  srcPath: string,
  contentHash: string,
  isVideo: boolean
): string {
  const thumbFile = `${contentHash.slice(0, 24)}.jpg`;
  const thumbPath = path.join(THUMB_DIR, thumbFile);
  if (fs.existsSync(thumbPath)) return thumbFile;

  fs.mkdirSync(THUMB_DIR, { recursive: true });
  try {
    if (isVideo) {
      execFileSync(
        'ffmpeg',
        [
          '-y',
          '-ss',
          '00:00:01',
          '-i',
          srcPath,
          '-vframes',
          '1',
          '-vf',
          'scale=480:-2',
          '-q:v',
          '4',
          thumbPath,
        ],
        { stdio: 'ignore' }
      );
    } else {
      execFileSync(
        'ffmpeg',
        [
          '-y',
          '-i',
          srcPath,
          '-vf',
          'scale=480:-2',
          '-q:v',
          '4',
          thumbPath,
        ],
        { stdio: 'ignore' }
      );
    }
  } catch {
    fs.copyFileSync(srcPath, thumbPath);
  }
  return thumbFile;
}

export function seedInitialLibraryIfNeeded(db: Database.Database): void {
  const rootCount = (db.prepare(`SELECT COUNT(*) as c FROM watched_roots`).get() as { c: number })
    .c;
  if (rootCount > 0) return;

  const startTime = new Date().toISOString();
  const rootRes = db
    .prepare(`INSERT INTO watched_roots (path, label, last_scanned_at) VALUES (?, ?, ?)`)
    .run(SAMPLE_LIBRARY_DIR, 'Personal Archive', startTime);
  const rootId = Number(rootRes.lastInsertRowid);

  // Pre-seed known people with centroid embeddings from imported face tags
  ensurePerson(db, 'Elena Conti', EMBEDDINGS.elena);
  ensurePerson(db, 'Marco Bellini', EMBEDDINGS.marco);
  ensurePerson(db, 'Sofia Rossi', EMBEDDINGS.sofia);

  const insertMedia = db.prepare(`
    INSERT INTO media (
      content_hash, folder_id, rel_path, filename, format, media_type,
      file_size, mtime_ms, width, height, duration_sec, orientation,
      taken_at, camera_make, camera_model, lens_model, focal_length,
      aperture, shutter_speed, iso, lat, lon, location_name, rating,
      thumb_file, source_file, is_benchmark
    ) VALUES (
      @content_hash, @folder_id, @rel_path, @filename, @format, @media_type,
      @file_size, @mtime_ms, @width, @height, @duration_sec, 1,
      @taken_at, @camera_make, @camera_model, @lens_model, @focal_length,
      @aperture, @shutter_speed, @iso, @lat, @lon, @location_name, @rating,
      @thumb_file, @source_file, 0
    )
  `);

  const linkTag = db.prepare(
    `INSERT OR IGNORE INTO media_tags (media_id, tag_id, source) VALUES (?, ?, 'xmp_import')`
  );
  const insertFace = db.prepare(`
    INSERT INTO face_regions (
      media_id, person_id, suggested_person_id, status, confidence,
      x, y, w, h, embedding_json, source
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
  `);

  let added = 0;

  for (const spec of SEED_SPECS) {
    const relPath = `${spec.folderRel}/${spec.filename}`;
    const fullDiskPath = path.join(SAMPLE_LIBRARY_DIR, relPath);
    generateMediaAssetOnDisk(spec, fullDiskPath);

    const stat = fs.statSync(fullDiskPath);
    const hash = computeSha256(fullDiskPath);
    const thumbFile = generateThumbnail(fullDiskPath, hash, spec.mediaType === 'video');
    const folderId = ensureFolderHierarchy(db, rootId, spec.folderRel);

    const mediaRes = insertMedia.run({
      content_hash: hash,
      folder_id: folderId,
      rel_path: relPath,
      filename: spec.filename,
      format: spec.format,
      media_type: spec.mediaType,
      file_size: stat.size,
      mtime_ms: Math.floor(stat.mtimeMs),
      width: spec.width,
      height: spec.height,
      duration_sec: spec.durationSec ?? null,
      taken_at: spec.takenAt,
      camera_make: spec.cameraMake,
      camera_model: spec.cameraModel,
      lens_model: spec.lensModel,
      focal_length: spec.focalLength,
      aperture: spec.aperture,
      shutter_speed: spec.shutterSpeed,
      iso: spec.iso,
      lat: spec.lat,
      lon: spec.lon,
      location_name: spec.locationName,
      rating: spec.rating,
      thumb_file: thumbFile,
      source_file: fullDiskPath,
    });
    const mediaId = Number(mediaRes.lastInsertRowid);
    added++;

    for (const tagPath of spec.tags) {
      const tagId = ensureTagPath(db, tagPath);
      linkTag.run(mediaId, tagId);
    }

    if (spec.faces) {
      for (const face of spec.faces) {
        const personId = face.personName ? ensurePerson(db, face.personName, face.embedding) : null;
        const suggestedPersonId = face.suggestedPersonName
          ? ensurePerson(db, face.suggestedPersonName)
          : null;
        const faceRes = insertFace.run(
          mediaId,
          personId,
          suggestedPersonId,
          face.status,
          face.confidence,
          face.x,
          face.y,
          face.w,
          face.h,
          JSON.stringify(face.embedding),
          face.source
        );
        if (personId && face.status === 'confirmed') {
          db.prepare(`UPDATE people SET cover_face_id = COALESCE(cover_face_id, ?) WHERE id = ?`).run(
            Number(faceRes.lastInsertRowid),
            personId
          );
        }
      }
    }
  }

  rebuildTagFullPaths(db);

  db.prepare(
    `INSERT INTO rescan_log (root_id, started_at, finished_at, added_count, moved_count, deleted_count, unchanged_count)
     VALUES (?, ?, ?, ?, 0, 0, 0)`
  ).run(rootId, startTime, new Date().toISOString(), added);
  db.pragma('wal_checkpoint(TRUNCATE)');
}
