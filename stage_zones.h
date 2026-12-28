// The two editors share Program codes, but have different keyboard geometry.
int zoneDrag = -1, zoneGeneration = 0, zoneStart = 0;
bool zonesEnabled() const { return editRead(40, 1) && editRead(41, 3); }
static MixBox zoneLane(int i) { return {0, 424.f + sprites[i] * 22, 1200, 22}; }
static MixBox zoneSwitch(int j) { return {144.f + j * 300, 585, 69, 27}; }
static MixBox zoneFade(int j, int k) { return {zoneSwitch(j).getX() + 147 + k * 43, 585, 39, 27}; }
static MixBox zoneBack() { return {1064, 585, 120, 27}; }
static MixBox zoneEnable() { return {16, 585, 106, 27}; }
float zoneX(int point) const { return keyArea(Piano::points[point]).getX(); }
MixBox zoneMarker(int point) const { return {zoneX(point) - 22, 393, 44, 30}; }
int zoneIndex(float x, bool studio) const {
    int index = 0;
    for (int j = 0; j < 3; ++j)
        if (editRead(41 + j, 1) && x >= (studio ? studioEdge(j) : zoneX(studioPoint(j))))
            ++index;
    return index;
}
void assignZone(int layer, int start, int end) {
    int count = 1;
    for (int j = 0; j < 3; ++j)
        count += editRead(41 + j, 1);
    if (count < 2 || start >= count || !editRead(40, 1))
        return;
    // Program stores a contiguous interval of visible bands, including merged zones.
    const int lo = jmin(start, end), hi = jmax(start, end);
    constexpr int codes[4][4] = {{0, 2, 4, 5}, {0, 1, 3, 6}, {0, 0, 9, 8}, {0, 0, 0, 10}};
    int code = count == 4 ? codes[lo][hi]
               : hi == count - 1 ? (lo == 0 ? 5 : lo == hi ? 10 : 6)
                                 : codes[lo][hi];
    editWrite(layerBits[layer] + (isSyn(layer) ? 50 : 0), 4, code);
    if (pending)
        commitPatch();
}
int closestPoint(int j, float x, bool studio) const {
    float distance = 1.e6f;
    int pick = 0;
    for (int k = 1; k <= 11; ++k) {
        float d = std::abs((studio ? studioKey(Piano::points[k]).getX() : zoneX(k)) - x);
        if (studioPointValid(j, k) && d < distance) {
            distance = d;
            pick = k;
        }
    }
    return pick;
}
void movePoint(int j, float x, bool studio) {
    int point = closestPoint(j, x, studio);
    if (point)
        editWrite(44 + 4 * j, 4, point - 1);
    if (pending)
        commitPatch();
}
int zoneHandle(Point<float> a) const {
    for (int j = 0; j < 3; ++j)
        if (editRead(41 + j, 1) && zoneMarker(studioPoint(j)).contains(a))
            return j;
    return -1;
}
int zoneHoverAt(Point<float> a) const {
    if (a.y < 424) {
        for (int k = 1; k <= 11; ++k)
            if (zoneMarker(k).contains(a))
                return 200 + k;
    } else if (zonesEnabled() && a.x >= keyArea(21).getX() && a.x < keyArea(108).getRight()) {
        for (int i = 0; i < 7; ++i)
            if (zoneLane(i).contains(a))
                return 220 + i * 4 + zoneIndex(a.x, false);
    }
    return -1;
}
MouseCursor::StandardCursorType zoneCursor(Point<float> a) const {
    if (zoneHandle(a) >= 0)
        return MouseCursor::LeftRightResizeCursor;
    if (a.y < 424) {
        for (int k = 1; k <= 11; ++k)
            if (zoneMarker(k).contains(a))
                return MouseCursor::PointingHandCursor;
        return MouseCursor::NormalCursor;
    }
    return MouseCursor::PointingHandCursor;
}
void zoneMove(Point<float> a) {
    if (zoneGeneration != p.generation || !p.programReady())
        return;
    if (zoneDrag >= 3)
        assignZone(zoneDrag - 3, zoneStart, zoneIndex(a.x, false));
    else if (zoneDrag >= 0)
        movePoint(zoneDrag, a.x, false);
}
void zoneWheel(Point<float> a, int step) {
    for (int j = 0; j < 3; ++j) {
        if (!editRead(41 + j, 1))
            continue;
        if (zoneHandle(a) == j || zoneSwitch(j).contains(a)) {
            int k = studioPoint(j) + step;
            if (k >= 1 && k <= 11 && studioPointValid(j, k))
                movePoint(j, zoneX(k), false);
            return;
        }
    }
}
void enablePoint(int j, int point) {
    editWrite(41 + j, 1, point != 0);
    if (point)
        editWrite(44 + 4 * j, 4, point - 1);
    editWrite(40, 1, editRead(41, 3) != 0);
}
void zoneDown(Point<float> a) {
    if (zoneBack().contains(a))
        return showDock(false, false);
    if (!p.programReady() || generation != p.generation)
        return;
    recorded = false;
    zoneGeneration = generation;
    zoneDrag = zoneHandle(a);
    if (zoneDrag >= 0)
        return;
    // Clicking a free note on the ruler adds the nearest available Low/Mid/High split.
    for (int k = 1; k <= 11; ++k) {
        if (!zoneMarker(k).contains(a))
            continue;
        int best = 100;
        for (int j = 0; j < 3; ++j) {
            int distance = std::abs(k - (3 + j * 2));
            if (!editRead(41 + j, 1) && studioPointValid(j, k) && distance < best) {
                best = distance;
                zoneDrag = j;
            }
        }
        if (zoneDrag >= 0) {
            enablePoint(zoneDrag, k);
            commitPatch();
        }
        return;
    }
    if (zoneEnable().contains(a)) {
        if (!editRead(41, 3))
            enablePoint(1, 5);
        else
            editWrite(40, 1, !editRead(40, 1));
        return commitPatch();
    }
    for (int j = 0; j < 3; ++j) {
        if (zoneSwitch(j).contains(a)) {
            bool on = editRead(41 + j, 1);
            int preferred = editRead(44 + 4 * j, 4) ? studioPoint(j) : 3 + j * 2;
            int point = on ? 0 : closestPoint(j, zoneX(preferred), false);
            if (on || point)
                enablePoint(j, point);
            else
                flash("SPLIT", "Move adjacent split first");
            return commitPatch();
        }
        for (int k = 0; k < 3; ++k)
            if (zoneFade(j, k).contains(a)) {
                editWrite(56 + 2 * j, 2, k);
                return commitPatch();
            }
    }
    for (int i = 0; i < 7; ++i) {
        if (!zoneLane(i).contains(a))
            continue;
        if (a.x < keyArea(21).getX())
            return selectStrip(40 + i, a);
        if (a.x >= keyArea(108).getRight())
            return mixerAction(mixSolo + i);
        mixerAction(mixFocus + i);
        if (zonesEnabled()) {
            zoneDrag = 3 + i;
            zoneStart = zoneIndex(a.x, false);
            zoneMove(a);
        }
        return;
    }
}
void paintZones(Graphics &g, int mask) {
    const float left = keyArea(21).getX(), right = keyArea(108).getRight();
    bool enabled = zonesEnabled();
    stFill(g, {0, 392, 1200, 32}, 0xff171a1f);
    for (int k = 1; k <= 11; ++k) {
        auto b = zoneMarker(k);
        stFill(g, {b.getCentreX(), 392, 1, 7}, stDim);
        label(g, b.translated(0, 2), splitName(k), 14, mixHover == 200 + k ? stBlue : grey);
    }
    for (int i = 0; i < 7; ++i) {
        auto lane = zoneLane(i);
        float y = lane.getY(), bottom = y + 20;
        uint32 col = studioColour(i);
        bool on = mask & (1 << i);
        stFill(g, lane.withHeight(21), focused == i ? 0xff3e444b : 0xff202327);
        if (enabled && mixHover >= 220 + i * 4 && mixHover < 224 + i * 4) {
            float start = left;
            int band = 0;
            for (int j = 0; j <= 3; ++j) {
                if (j < 3 && !editRead(41 + j, 1))
                    continue;
                float end = j == 3 ? right : zoneX(studioPoint(j));
                if (mixHover == 220 + i * 4 + band++)
                    stFill(g, {start, y, end - start, 21}, 0x26ffffff);
                start = end;
            }
        }
        stFill(g, {0, y, left, 21}, on ? col : 0xff303337);
        String name = String(partName[i]).substring(0, 1) + " " + String(partName[i]).getLastCharacters(1);
        label(g, {0, y, left, 21}, name, 14, on ? stDark : grey);
        stFill(g, {right, y, 1200 - right, 21}, p.solo == i ? 0xffffc76a : 0xff303337);
        label(g, {right, y, 1200 - right, 21}, "S", 14, p.solo == i ? stDark : grey);
        Path line;
        float prev = bottom;
        for (int n = 21; n <= 108; ++n) {
            auto key = keyArea(n);
            float h = 17.f * (enabled ? studioGain(i, n) : 1.f);
            if (n == 21)
                line.startNewSubPath(left, bottom - h);
            if (!black(n)) {
                stFill(g, {key.getX(), y, 1, 21}, 0x12ffffff);
                for (int j = 0; j < 3; ++j)
                    if (enabled && editRead(41 + j, 1) && !studioFade(j) && Piano::points[studioPoint(j)] == n) {
                        line.lineTo(key.getX(), prev);
                        line.lineTo(key.getX(), bottom - h);
                    }
            }
            line.lineTo(key.getCentreX(), bottom - h);
            if (on && h > 0 && (p.lights[n] || held == n))
                stFill(g, {key.getCentreX() - 2, bottom - h, 4, h}, stText);
            prev = bottom - h;
        }
        line.lineTo(right, prev);
        g.setColour(Colour(col).withAlpha(on ? 1.f : .44f));
        g.strokePath(line, PathStrokeType(1.2f));
        line.lineTo(right, bottom);
        line.lineTo(left, bottom);
        line.closeSubPath();
        g.setColour(Colour(col).withAlpha(on ? .45f : .1f));
        g.fillPath(line);
    }
    cap(g, zoneEnable(), enabled ? "Split on" : "Split off", enabled);
    cap(g, zoneBack(), "Mixer", false);
    for (int j = 0; j < 3; ++j) {
        bool on = editRead(41 + j, 1);
        int k = studioPoint(j);
        auto b = zoneSwitch(j);
        if (on) {
            auto m = zoneMarker(k);
            stFill(g, {m.getCentreX() - 1, 392, 2, 186}, enabled ? stBlue : stDim);
            stFill(g, m.reduced(1, 3), enabled ? stBlue : stSub, 3);
            label(g, m, splitName(k), 16, stDark);
        }
        cap(g, b, String(j == 0 ? "Low  " : j == 1 ? "Mid  " : "High  ") + (on ? splitName(k) : "Off"), on);
        label(g, {b.getRight(), 585, 78, 27}, "X-FADE", 13, grey);
        for (int f = 0; f < 3; ++f) {
            auto box = zoneFade(j, f);
            bool lit = studioFade(j) == f;
            stFill(g, box, lit ? (on ? stBlue : stDim) : stDark, 3);
            label(g, box, f ? String(6 * f) : "Off", 14, lit ? stDark : grey);
        }
    }
}
