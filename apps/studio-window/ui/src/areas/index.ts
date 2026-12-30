// The areas of the window, in the order of their tabs. A new one is one line here.

import type { Area } from "../app.js";
import { cars } from "./cars/cars.js";
import { paint } from "./paint/paint.js";
import { liveries } from "./liveries/liveries.js";
import { menus } from "./menus/menus.js";
import { pictures } from "./pictures/pictures.js";
import { sounds } from "./sounds/sounds.js";
import { scripts } from "./scripts/scripts.js";
import { data } from "./data/data.js";
import { championships } from "./championships/championships.js";
import { publish } from "./publish/publish.js";
import { tracks } from "./tracks/tracks.js";
import { test } from "./test/test.js";

export const areas: Area[] = [cars, paint, liveries, tracks, menus, pictures, sounds, data, championships, scripts, test, publish];
