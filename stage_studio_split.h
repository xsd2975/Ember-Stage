// The assignment lanes use the same x coordinates as the playable keyboard.
const bool enabled = editRead(40, 1) && editRead(41, 3);
rect({0, 0, 1200, 152}, 0xff26292c);
heading({14, 0, 90, 40}, "SPLIT", stText);
heading({108, 0, 215, 40}, "KEY POSITION", stText);
heading({840, 0, 140, 40}, "CROSSFADE", stText);
button({1088, 6, 100, 28}, "Done", SK::action, doneSplit, true, stText);
for (int j = 0; j < 3; ++j) {
    float y = 40.f + 36 * j;
    const bool on = editRead(41 + j, 1);
    text({14, y, 88, 30}, choiceOf(j, {"Low", "Mid", "High"}), 16, on ? stText : stSub, left);
    for (int k = 0; k < 12; ++k) {
        auto b = stCell({108, y, 708, 30}, k, 12, 4);
        bool selected = k ? on && studioPoint(j) == k : !on;
        if (k && !studioPointValid(j, k))
            text(b, splitName(k), 15, stDim);
        else
            button(b, splitName(k), SK::point, 12 * j + k, selected, k ? stBlue : stSub);
    }
    for (int k = 0; k < 3; ++k) {
        int id = 3 * j + k;
        String title = studioHot(SK::fade, id) && k ? String(k * 6) + " semitones"
                                                    : choiceOf(k, {"Off", "Narrow", "Wide"});
        button(stCell({840, y, 348, 30}, k, 3, 4), title, SK::fade, id, studioFade(j) == k,
               on ? stBlue : stSub);
    }
}
if (editRead(41, 3))
    button({12, 158, 86, 28}, enabled ? "Split on" : "Bypassed", SK::action, bypassSplit, enabled, stBlue);
else
    text({12, 158, 86, 28}, "Zones", 15, stSub);
if (!enabled)
    text({108, 154, 1079, 36},
         editRead(41, 3) ? "Full range   /   Split bypassed"
                         : "Select a split point above to divide the keyboard",
         15, stSub);
for (int r = 0; r < 7; ++r) {
    int i = studioLayers[r];
    auto lane = studioLane(r);
    float y = lane.getY();
    auto col = studioColour(i);
    bool on = p.layers[p.scene.load()] & (1 << i);
    bool hot = hit(lane.withWidth(108), SK::layer, i);
    rect(lane, layer == i ? 0xff383c41 : hot ? 0xff303339 : 0xff24272b);
    power({2, y, 28, 32}, switches[i], col);
    text({32, y, 76, 32}, partName[i], 15, layer == i || on ? col : stSub, left);
    if (layer == i)
        rect(lane.withWidth(2), col);
    if (enabled) {
        float x = 108;
        int regionIndex = 0;
        for (int j = 0; j <= 3; ++j) {
            if (j < 3 && !editRead(41 + j, 1))
                continue;
            float end = j == 3 ? 1187 : studioEdge(j);
            SBox band(x, y, end - x, 32);
            if (hit(band, SK::zone, i * 4 + regionIndex))
                rect(band, 0x15ffffff);
            ++regionIndex;
            x = end;
        }
    }
    if (!canvas || !canvas->clipRegionIntersects(lane.toNearestInt()))
        continue;
    // Gain at each key, including overlaps between neighbouring crossfades.
    Path shape;
    float bottom = y + 28;
    shape.startNewSubPath(108, bottom);
    for (int n = 21; n <= 108; ++n) {
        auto b = studioKey(n);
        float top = bottom - 24.f * (enabled ? studioGain(i, n) : 1.f);
        if (n == 21)
            shape.lineTo(108, top);
        if (enabled && !black(n)) {
            for (int j = 0; j < 3; ++j)
                if (editRead(41 + j, 1) && !studioFade(j) && Piano::points[studioPoint(j)] == n) {
                    shape.lineTo(b.getX(), bottom - 24.f * studioGain(i, n - 1));
                    shape.lineTo(b.getX(), top);
                }
        }
        shape.lineTo(b.getCentreX(), top);
        if (n == 108)
            shape.lineTo(1187, top);
    }
    shape.lineTo(1187, bottom);
    shape.closeSubPath();
    canvas->setColour(Colour(col).withAlpha(on ? .43f : .09f));
    canvas->fillPath(shape);
    canvas->setColour(Colour(col).withAlpha(on ? .95f : .34f));
    canvas->strokePath(shape, PathStrokeType(1.2f));
    if (on)
        for (int key = 21; key <= 108; ++key) {
            if (!p.lights[key].load() && held != key)
                continue;
            float h = 24 * (enabled ? studioGain(i, key) : 1.f);
            if (h > 0)
                rect({studioKey(key).getCentreX() - 2, bottom - h, 4, h}, stText, 1);
        }
}
if (enabled) {
    float x = 108;
    int regionIndex = 0;
    for (int j = 0; j <= 3; ++j) {
        if (j < 3 && !editRead(41 + j, 1))
            continue;
        float end = j == 3 ? 1187 : studioEdge(j);
        text({x, 154, end - x, 36}, "Zone " + String(++regionIndex), 15, stSub);
        if (j < 3) {
            SBox mark(end - 22, 158, 44, 28);
            bool hot = hit(mark, SK::split, j);
            rect({end - 1, 186, 2, 251}, 0xff97b5c6);
            rect(mark, hot ? stText : stBlue, 3);
            text(mark, splitName(studioPoint(j)), 15, stDark);
        }
        x = end;
    }
}
