// Included inside Face. Synth pages and Shift functions follow manual pp. 27-37.
// Only navigation lives here. Every parameter and lamp reads the edited Program.
int synPage = 190, synArpPage = 0, synStep = 0;
bool synList = false, synInfo = false;
bool synListCategories = false;
struct SynthBank {
    String name;
    Array<File> files;
};
std::vector<SynthBank> synBanks;
File synSizeFile;
String synSize;

void resetSynthUI() {
    synPage = 190;
    synArpPage = synStep = 0;
    synList = synInfo = false;
}

int synUI() const {
    return synLayer == 0 ? 2 : 4 + synLayer;
}
int synPerf() const {
    return (363 + 51 * synLayer) * 8;
}
int synVoice() const {
    return (516 + 48 * synLayer) * 8;
}
int synP(int bit, int width = 1) const {
    return editRead(synPerf() + bit, width);
}
int synV(int bit, int width = 1) const {
    return editRead(synVoice() + bit, width);
}
static int synSigned(int n, int width) {
    int sign = 1 << (width - 1);
    return (n ^ sign) - sign;
}
static String synNumber(int n) {
    return n > 0 ? "+" + String(n) : String(n);
}
static String synSwitch(int n) {
    return n ? "ON" : "OFF";
}

// Use the MIDI editor's boundaries for panel knobs, Shift actions,
// Morph assignments and pattern cells. Section Edit already fans out.
void synWrite(int bit, int width, int value) {
    value &= (1 << width) - 1;
    editWrite(bit, width, value);
    if (sectionEdit)
        return;
    for (auto &group : Piano::MidiMap::synthGroups) {
        const int pos = bit - group.start(synLayer);
        if (pos < 0 || pos + width > group.width() || !editRead(group.flag, 1))
            continue;
        for (int i = 0; i < 3; ++i)
            if (i != synLayer)
                writeField(group.start(i) + pos, width, value);
    }
}
void synLink(int id) {
    for (auto &group : Piano::MidiMap::synthGroups) {
        if (group.button != id)
            continue;
        const int enable = !editRead(group.flag, 1);
        remember();
        if (enable) {
            Piano::MidiFocus focus;
            focus.synth = synLayer;
            Piano::MidiMap::link(edit, group.flag, focus);
        }
        edit.set(group.flag, 1, enable);
        flash(group.name, synSwitch(enable), "SYNTH A / B / C");
        return;
    }
}

// Voice selectors are indexed in file order, not the order of the manual.
struct SynthCategory {
    const char *name;
    int count;
    const char *waves[14];
};
SynthCategory synCategory(int type, int cat) const {
    static constexpr SynthCategory analog[] = {
        {"PURE", 7, {"Sine", "Triangle", "Saw", "Square", "Pulse 33", "Pulse 10", "White Noise"}},
        {"SUB OSC", 3, {"Square Sub Saw", "Pulse Sub Saw", "Sine Sub Saw"}},
        {"SYNC",
         9,
         {"Sync Sine", "Sync Triangle", "Sync Saw", "Sync Square", "Sync Pulse 33", "Sync Pulse 10",
          "Chop Saw", "Chop Saw 2", "Chop Square"}},
        {"SHAPE", 5, {"Triangle", "Saw", "Square", "Half Sine", "Parabolic"}},
        {"SHP SINE", 7, {"Saw", "Square", "Pulse", "Squeeze", "Fold", "ESaw", "ESquare"}},
        {"MULTI",
         6,
         {"Multi Saw", "Multi Saw 8ve", "Multi Saw 5th", "Multi Saw 5th+", "Multi Saw 8ve 8ve+",
          "Multi Saw 8ve 5th+"}},
        {"SUPER", 5, {"Super Saw", "Super Square", "Super Organ", "Super Saw Bright", "Super Square Bright"}},
        {"MISC", 3, {"Pink Noise", "Red Noise", "Bell"}},
    };
    static constexpr SynthCategory wave[] = {
        {"BELL/TINE", 6, {"Bell", "Bar 1", "Bar 2", "Tines", "Marimba", "Tubular Bells"}},
        {"ACOUSTIC", 6, {"Flute 1", "Flute 2", "Clarinet 1", "Clarinet 2", "Alto Sax", "Tenor Sax"}},
        {"DIGITAL",
         14,
         {"2nd Spectra", "3rd Spectra", "4th Spectra", "5th Spectra", "6th Spectra", "7th Spectra",
          "8th Spectra", "Saw Random", "Saw Bright", "Saw NoFund", "Square Bright", "Ice 1", "Ice 2",
          "Triplets"}},
        {"ORGAN",
         10,
         {"Second", "Third", "Jimmy Smith", "Blues", "Gospel", "Church", "Squabble", "Full Organ",
          "Full Organ+", "Principal"}},
        {"KEYS",
         10,
         {"EPiano 1", "EPiano 2", "EPiano 3", "DX 1", "DX 2", "Full Tines", "AcPiano", "Clavinet 1",
          "Clavinet 2", "Clavinet 3"}},
    };
    if (type == 3)
        return wave[jmin(4, cat)];
    if (type == 1 || type == 2) {
        static constexpr const char *algorithms[] = {"A", "B", "C", "D", "E"};
        return {algorithms[jmin(4, cat)], type == 1 ? 25 : 61, {}};
    }
    if (editVersion() >= 309)
        return analog[cat];
    // Old banks kept bell and noise separate and had no Sub Osc category.
    if (cat == 6)
        return {"BELL", 1, {"Bell"}};
    if (cat == 7)
        return {"NOISE", 3, {"White Noise", "Pink Noise", "Red Noise"}};
    static constexpr int old[] = {0, 3, 4, 5, 6, 2};
    auto result = analog[old[cat]];
    if (cat == 0)
        result.count = 6;
    return result;
}
String synWave(int item) const {
    int type = synV(2, 2);
    auto category = synCategory(type, synV(7, 3));
    if (item < 0 || item >= category.count)
        return {};
    if (type == 1)
        return "FM-H " + String(category.name) + "   " + (item ? String(item) : String("0.5")) + ":1";
    if (type == 2)
        return "FM-I " + String(category.name) + "   " + synNumber(item - 12) + " st";
    return category.waves[item];
}

void synInit(bool layerInit = false) {
    // Sound Init retains the source (p. 37). Layer Init restores a plain
    // waveform and exits both parameter and FX groups (p. 43). Remove
    // links before resetting so no other layer's sound is overwritten.
    remember();
    int v = synVoice(), a = synPerf();
    if (layerInit || !sectionEdit)
        for (auto &group : Piano::MidiMap::synthGroups)
            edit.set(group.flag, 1, 0);
    if (layerInit) {
        sectionEdit = fxSynthGroup = false;
        publishFocus();
        edit.paths[synUI()].clear();
        edit.set(a, 1, 1);
        edit.set(a + 80, 1, 0);
        edit.set(v + 2, 2, 0);
        edit.set(v + 7, 3, 0);
        edit.set(v + 11, 6, 0);
    }
    // Do not write through reserved bits 61..62 or across a group boundary.
    auto clearRange = [&](int first, int end) {
        for (int bit = first; bit < end; bit += 16)
            synWrite(v + bit, jmin(16, end - bit), 0);
    };
    clearRange(17, 61);
    clearRange(63, 119);
    clearRange(119, 187);
    clearRange(187, 210);
    clearRange(210, 333);
    clearRange(333, 347);
    for (int bit : {24, 91, 132, 163, 220, 251, 286})
        for (int i = 0; i < 3; ++i)
            synWrite(v + bit + 8 * i, 8, 127);
    synWrite(v + 70, 7, 59);
    if (currentIsInit())
        synWrite(v + 347, 1, 0); // Ember One Shot extension
    synWrite(v + 125, 7, 64);
    synWrite(v + 156, 7, 32);
    synWrite(v + 187, 7, 10);
    synWrite(v + 194, 7, 127);
    synWrite(v + 210, 3, 1);
    synWrite(v + 213, 7, 127);
    synWrite(v + 275, 2, 2);
    synWrite(v + 317, 7, 67);
    synWrite(v + 332, 1, synP(0));
    synWrite(v + 333, 7, 74);
    synWrite(v + 340, 6, 25);
    synWrite(a + 64, 8, 0);
    synWrite(a + 72, 8, 0);
    for (int bit = 127; bit < 298; bit += 16)
        synWrite(a + bit, jmin(16, 298 - bit), 0);
    synWrite(a + 298, 2, 0);
    for (int bit : {139, 147, 155, 174, 182, 190})
        synWrite(a + bit, 8, 127);
    synWrite(a + 167, 7, 54);
    synWrite(a + 198, 4, 14);
    synWrite(a + 364, 5, 6);
    resetSynthUI();
    flash("SOUND INIT", "Synth " + String::charToString('A' + synLayer), "Source retained");
}

static constexpr int synDelayTimes[] = {1, 6, 11, 19};
int synDelay() const {
    int d = synP(364, 5), version = editVersion();
    if (!d && (version == 304 || version == 308 || version == 309)) {
        return synDelayTimes[synP(67, 2)];
    }
    return jmin(29, d);
}
int synDelayStep(int delta, bool wrap) const {
    // Keep imported continuous times until the first edit in either view.
    const auto *times = synDelayTimes;
    int d = synDelay();
    int next = delta > 0 ? int(std::upper_bound(times, times + 4, d) - times) + delta - 1
                         : int(std::lower_bound(times, times + 4, d) - times) + delta;
    return times[wrap ? (next + 4) % 4 : jlimit(0, 3, next)];
}
int synVibRateStep() const { return (synV(333, 7) * 60 + 63) / 127; }
String synVibReadout(int id) const {
    if (id == 275)
        return String(2. + synVibRateStep() / 10., 1) + " Hz";
    if (id == 276)
        return String(synV(340, 6) / 5., 1);
    return String((synDelay() + 1) / 10., 1) + " s";
}
String synTrackName() const {
    int tracking = synV(275, 2);
    return tracking ? String(tracking) + "/3" : String("OFF");
}
int synADR() const {
    return synPage == 175 ? 63 : synPage == 177 ? 310 : 187;
}
int synLength() const {
    return jmin(16, 2 + synP(198, 4));
}
// Pattern words are MSB-first in the file, but the first step uses bits 1:0.
int synCell(int page, int pos) const {
    return (page == 2 ? 234 : page == 3 ? 202 : 266) + 30 - 2 * pos;
}

static constexpr const char *synTypeNames[] = {"ANALOG", "FM-H", "FM-I", "WAVE"};
static constexpr const char *synLfoNames[] = {"Triangle", "Saw Down", "Saw Up", "Square", "S / H"};
static constexpr const char *synTargets[] = {"OFF", "OSC CTRL", "PITCH", "FILTER"};
static constexpr const char *synFilterNames[] = {"LP 12", "LP 24", "LP M", "LP+HP", "BP", "HP"};
static constexpr const char *synVibNames[] = {"OFF", "ON", "DELAY", "WHEEL", "A.T.", "PEDAL"};
static constexpr const char *synArpModes[] = {"ARP", "POLY", "GATE"};
static constexpr const char *synPatternNames[] = {"Straight", "Offbeat", "Pulse", "Echo", "Ping Pong"};

// A small editable set for Ember, independent of Nord's internal pattern bank.
int synPattern(bool apply = false, int select = 0) {
    const int steps = apply ? 16 : synLength();
    for (int i = 0; i < 5; ++i) {
        if (apply && i != select)
            continue;
        bool match = true;
        for (int n = 0; n < steps && match; ++n) {
            int gate = (i == 1 && n % 2 == 0) || (i == 2 && n % 4 == 3) ? 3 : 0;
            int accent = (i == 2 && n % 4 == 0) || (i == 3 && n % 2 == 0);
            int pan = i == 4 ? 1 + n % 2 : 0;
            int values[] = {gate, accent, pan};
            for (int j = 0; j < 3; ++j) {
                int bit = synCell(2 + j, n);
                if (apply)
                    synWrite(synPerf() + bit, 2, values[j]);
                else if (synP(bit, 2) != values[j])
                    match = false;
            }
        }
        if (match)
            return i;
    }
    return -1;
}
// Enumerate the local library on the first dial gesture, never during paint.
static String synSampleName(String stem) {
    return stem.contains(" - ") ? stem.fromFirstOccurrenceOf(" - ", false, false) : stem;
}
void synScan() {
    if (!synBanks.empty())
        return;
    auto root = p.library(2);
    if (p.libraryPaths().root == File{}) return;
    Array<File> folders;
    if (root != File{} && root.isDirectory())
        folders = root.findChildFiles(File::findDirectories, false);
    for (auto &dir : p.artistFolder().findChildFiles(File::findDirectories, false, "@*"))
        if (dir.getChildFile("import.tsv").existsAsFile() && !dir.getChildFile("hidden").exists())
            folders.add(dir);
    folders.sort();
    for (const auto &dir : folders) {
        auto files = dir.findChildFiles(File::findFiles, false, "*.nsmp;*.nsmp3;*.nsmp4");
        for (int i = files.size(); --i >= 0;)
            if (indexedFile(files[i]) && !librarySize(files[i])) files.remove(i);
        if (files.isEmpty())
            continue;
        std::sort(files.begin(), files.end(), [](const File &a, const File &b) {
            return synSampleName(a.getFileNameWithoutExtension())
                       .compareNatural(synSampleName(b.getFileNameWithoutExtension())) < 0;
        });
        synBanks.push_back({dir.getFileName(), std::move(files)});
    }
}
int synBankIndex(const File &file) const {
    auto folder = file.getParentDirectory().getFileName();
    for (int i = 0; i < (int)synBanks.size(); ++i)
        if (synBanks[i].name == folder)
            return i;
    return -1;
}
void synSampleDial(int index, int delta) {
    synList = shifted && index > 0;
    synListCategories = index == 1;
    auto current = pianoFile(synUI());
    if (!index) {
        if (shifted) {
            synInfo = delta > 0;
            if (synInfo && current != File{}) {
                synSizeFile = current;
                synSize = String(librarySize(current) / 1048576., 2) + " MB";
            }
        } else
            synWrite(synVoice() + 346, 1, delta > 0);
        return;
    }
    synScan();
    if (synBanks.empty())
        return flash("SAMPLE LIBRARY", "No local samples");
    const int last = (int)synBanks.size() - 1;
    int bank = synBankIndex(current);
    if (bank < 0)
        bank = delta > 0 ? 0 : last;
    else if (index == 1)
        bank = jlimit(0, last, bank + delta);
    auto &files = synBanks[bank].files;
    int pos = files.indexOf(current);
    if (index == 2)
        pos = pos < 0 ? (delta > 0 ? 0 : files.size() - 1) : jlimit(0, files.size() - 1, pos + delta);
    else if (pos < 0)
        pos = 0;
    auto file = files[pos];
    if (current != file) {
        synInfo = false;
        chooseSound(synUI(), file);
    }
}
void synEncoder(int index, int delta) {
    const int v = synVoice(), a = synPerf();
    if (!delta)
        return;
    auto move = [&](int bit, int width, int hi, int lo = 0) {
        int n = editRead(bit, width);
        synWrite(bit, width, jlimit(lo, hi, (lo < 0 ? synSigned(n, width) : n) + delta));
    };
    switch (synPage) {
    case 190: {
        if (synP(80)) {
            const int bit = index == 2 ? 111 : 300 + 31 * index;
            const int base = synP(bit, 7);
            if (index < 2 && assignMorph >= 0 && !shifted) {
                const int target = bit + 7 + 8 * assignMorph;
                const int value = jlimit(0, 127, base + synP(target, 8) - 127 + delta);
                synWrite(a + target, 8, 127 + value - base);
                return flash("EXTERN CC MORPH", String(base) + "   ->   " + String(value));
            }
            return move(a + bit, 7, 127);
        }
        if (!synP(0))
            return synSampleDial(index, delta);
        int type = synV(2, 2), cat = synV(7, 3);
        synList = shifted && index == 2;
        if (index == 0) {
            int next = jlimit(0, 3, type + delta);
            if (next != type) {
                synWrite(v + 2, 2, next);
                synWrite(v + 7, 3, 0);
                synWrite(v + 11, 6, next == 1 ? 1 : next == 2 ? 12 : 0);
            }
        } else if (index == 1) {
            int next = jlimit(0, type == 0 ? 7 : 4, cat + delta);
            if (cat != next) {
                synWrite(v + 7, 3, next);
                if (type == 0 || type == 3)
                    synWrite(v + 11, 6, 0);
            }
        } else {
            move(v + 11, 6, synCategory(type, cat).count - 1);
        }
        break;
    }
    case 173:
        if (!index)
            move(v + 121, 3, 4);
        else if (index == 1)
            move(v + 119, 2, 3);
        else
            move(v + 156, 7, 127);
        break;
    case 174:
        if (!index)
            move(v + 55, 6, 24, -24);
        else if (index == 1)
            move(v + 48, 7, 50, -50);
        else if (!synP(0))
            move(v + 117, 2, 3);
        break;
    case 175:
    case 177:
    case 178:
        move(v + synADR() + 7 * index, 7, 127);
        break;
    case 176:
        if (!index)
            move(v + 210, 3, 5);
        else
            move(v + (index == 1 ? 275 : 277), 2, 3);
        break;
    case 195:
        if (index == 0)
            synArpPage = jlimit(0, 4, synArpPage + delta);
        else if (synArpPage == 0) {
            if (index == 1)
                move(a + 163, 2, 3);
            else
                move(a + 165, 1, 1);
        } else if (synArpPage == 1) {
            if (index == 1)
                synPattern(true, jlimit(0, 4, synPattern() + delta));
            else
                move(a + 198, 4, 14);
        } else if (index == 1) {
            synStep = jlimit(0, synLength() - 1, synStep + delta);
        } else {
            int pos = jmin(synStep, synLength() - 1);
            int bit = synCell(synArpPage, pos);
            if (synArpPage == 4) {
                // Stored order is centre / left / right. Dial goes left to right.
                int pan = synP(bit, 2);
                int next = jlimit(-1, 1, (pan == 1 ? -1 : pan == 2 ? 1 : 0) + delta);
                synWrite(a + bit, 2, next < 0 ? 1 : next > 0 ? 2 : 0);
            } else
                move(a + bit, 2, synArpPage == 2 ? 3 : 1);
        }
        synStep = jmin(synStep, synLength() - 1);
        break;
    case 196:
        if (!index)
            move(v + 333, 7, 127);
        else if (index == 1)
            move(v + 340, 6, 50);
        else
            synWrite(a + 364, 5, synDelayStep(delta, false));
        break;
    }
}

// Same mappings as artist_lfo, artist_arp, artist_filter and artist_voice.
String synRate(bool lfo, int n = -1) const {
    if (n < 0) n = lfo ? synV(125, 7) : synP(167, 7);
    if (lfo ? synV(124) : synP(166)) {
        static constexpr const char *meters[] = {"4 bars", "4 bars T", "2 bars", "2 bars T", "1/1", "1/1 T",
                                                 "1/2",    "1/2 T",    "1/4",    "1/4 T",    "1/8", "1/8 T",
                                                 "1/16",   "1/16 T",   "1/32",   "1/32 T",   "1/64"};
        return meters[lfo ? n * 17 / 128 : 6 + n * 9 / 128];
    }
    if (lfo)
        return String(synLfoHz(n), 2) + " Hz";
    return String(synArpBpm(n)) + " BPM";
}
static double synLfoHz(int n) {
    return std::floor(22.86015 * std::exp2(n / 9.)) * 21701.171875 / 16777216.;
}
static int synArpBpm(int n) {
    static constexpr int bpm[] = {
        16,  16,  18,  20,  24,  26,  28,  30,  34,  36,   38,   42,   44,   46,  48,  50,  54,  56,  58,
        60,  62,  64,  66,  68,  70,  72,  74,  76,  78,   78,   80,   82,   84,  86,  86,  88,  90,  92,
        94,  94,  96,  98,  100, 100, 102, 104, 106, 108,  108,  110,  112,  114, 116, 118, 120, 122, 124,
        126, 128, 130, 132, 134, 138, 140, 142, 146, 148,  152,  154,  158,  162, 166, 170, 174, 178, 182,
        186, 190, 196, 200, 204, 210, 216, 220, 226, 232,  238,  244,  252,  258, 266, 274, 282, 290, 298,
        308, 318, 328, 338, 350, 362, 376, 392, 410, 428,  450,  472,  494,  520, 546, 574, 602, 632, 662,
        696, 728, 762, 798, 834, 872, 910, 950, 990, 1030, 1072, 1114, 1156, 1200};
    return bpm[n];
}
static String synTime(int n, int stageIndex) {
    if (stageIndex == 1 && n == 127)
        return "SUSTAIN";
    double ms = synTimeMs(n, stageIndex);
    return ms < 1000 ? String(roundToInt(ms)) + " ms" : String(ms / 1000., 2) + " s";
}
static double synTimeMs(int n, int stageIndex) {
    static constexpr double coeff[2][8] = {
        {6.930575, 4.913750, -1.515237, 0.636626, -0.255488, 0.080711, -0.122500, 0.098585},
        {5.778420, 4.317247, -1.171293, 0.412687, -0.150771, 0.082245, -0.058784, 0.013466}};
    double t = 0.;
    for (int i = 7; i >= 0; --i)
        t = t * ((n - 64) / 64.) + coeff[stageIndex != 0][i];
    return std::exp(t);
}
static String synLevel(int dial) {
    return String(10. * dial / 127., 1);
}
static int synKnobIndex(int id) {
    return id >= 179 && id <= 185 ? id - 179 : id == 191 ? 7 : id == 192 ? 8 : id == 194 ? 9 : -1;
}
int synKnobBit(int index) const {
    static constexpr int offsets[] = {156, 125, 17, 84, 213, 244, 279, 167, 73, 132};
    return (index < 7 ? synVoice() : synPerf()) + offsets[index];
}
void synDial(int id, int delta) {
    static constexpr const char *names[] = {"LFO MOD AMT", "LFO RATE",  "OSC CTRL",       "OSC ENV AMT",
                                            "FILTER FREQ", "RESONANCE", "FILTER ENV AMT", "ARP RATE",
                                            "GLIDE",       "ARP RANGE"};
    auto idx = synKnobIndex(id);
    if (shifted && (id == 180 || id == 191)) {
        int clock = id == 180 ? synVoice() + 124 : synPerf() + 166;
        if (delta)
            synWrite(clock, 1, delta > 0);
        flash(id == 180 ? "LFO MASTER CLOCK" : "ARP MASTER CLOCK", synSwitch(editRead(clock, 1)),
              synRate(id == 180));
        return;
    }
    int bit = synKnobBit(idx), val = editRead(bit, 7);
    bool bipolar = id == 182;
    val = arpRange(id) ? changeRange(val, delta)
          : bipolar    ? jlimit(-60, 60, synSigned(val, 7) + delta)
                       : jlimit(0, 127, val + delta);
    if (delta)
        synWrite(bit, 7, val);
    String name = names[idx], value = synLevel(val);
    if (id == 180 || id == 191)
        value = synRate(id == 180);
    else if (bipolar)
        value = String(val / 6., 1);
    else if (id == 183) {
        auto extra = jmax(0, val - 117);
        value = String(roundToInt(281.25 * std::exp2((val - 52 + 0.06 * extra * extra) / 12.))) + " Hz";
    } else if (id == 184 && synV(210, 3) == 3) {
        name = "HP FILTER FREQ";
        value = String(roundToInt(19.5 * std::exp2(val / 127. * 10.6))) + " Hz";
    } else if (id == 194) {
        if (synP(128, 2) == 2)
            name = "GATE ENV";
        else
            value = String(1. + jmin(12, val / 8) * .25, 2) + " oct";
    }
    flash(name, value, "SYNTH " + String::charToString('A' + synLayer));
}

void synthAction(int id, int delta) {
    if (id >= 170 && id <= 172)
        return synEncoder(id - 170, delta);
    if (synKnobIndex(id) >= 0)
        return synDial(id, delta);
    if (delta)
        return;
    int a = synPerf(), v = synVoice();
    auto toggle = [&](int bit, const char *name) {
        int n = 1 - editRead(bit, 1);
        synWrite(bit, 1, n);
        flash(name, synSwitch(n));
    };
    auto cycle = [&](int bit, int width, int count) {
        int n = (editRead(bit, width) + 1) % count;
        synWrite(bit, width, n);
        return n;
    };
    if ((id >= 173 && id <= 178) || id == 190 || id == 195 || id == 196) {
        if (id == 190 && synP(80))
            return resetSynthUI();
        if (shifted && (id == 173 || id == 176 || id == 195))
            return synLink(id);
        if (shifted && id == 190)
            return synInit();
        if (shifted && id == 174)
            return toggle(v + 115, "ENV TO PITCH");
        if (shifted && id == 175)
            return toggle(v + 116, "OSC VELOCITY");
        if (shifted && id == 177)
            return toggle(v + 331, "FILTER VELOCITY");
        if (shifted && id == 178)
            return flash("AMP VELOCITY", String(cycle(v + 208, 2, 4)));
        if (id == 190 && !synP(0) && synPage == 190 && !synList && !synInfo)
            pickSound(synUI());
        synPage = id;
        synList = synInfo = false;
        return;
    }
    switch (id) {
    case 166:
        if (!shifted)
            toggle(2855, "KB HOLD");
        else {
            int follow = 1 - synP(126);
            synWrite(a + 126, 1, follow);
            flash("KB HOLD EXCLUDE", synSwitch(!follow));
        }
        break;
    case 167:
        toggle(a + (shifted ? 131 : 127), shifted ? "KB SYNC" : "ARP RUN");
        break;
    case 168:
    case 169:
        if (shifted)
            zoneMenu(synUI());
        else
            octave(synUI(), id == 168 ? -1 : 1);
        break;
    case 186:
        flash("LFO TARGET", synTargets[cycle(v + 119, 2, 4)]);
        break;
    case 187:
        toggle(v + 332, "FILTER");
        break;
    case 188:
        flash("UNISON", String(cycle(a + 298, 2, 4)));
        break;
    case 189:
        if (shifted || synP(80))
            return setExternMode(!synP(80));
        resetSynthUI();
        if (synP(0)) {
            // The picker switches to Samples on success. Cancel keeps the oscillator.
            pickSound(synUI());
        } else {
            synWrite(a + 80, 1, 0);
            synWrite(a, 1, 1);
            flash("SYNTH MODE", "ANALOG");
        }
        break;
    case 193:
        if (shifted)
            toggle(a + 130, "ARP PATTERN");
        else
            flash("ARP MODE", synArpModes[cycle(a + 128, 2, 3)]);
        break;
    case 197: {
        static constexpr const char *priority[] = {"LAST", "LOW", "HIGH"};
        static constexpr const char *voices[] = {"POLY", "MONO", "LEGATO"};
        if (shifted)
            flash("NOTE PRIORITY", priority[cycle(a + 71, 2, 3)]);
        else
            flash("VOICE", voices[cycle(a + 69, 2, 3)]);
        break;
    }
    case 198:
        flash("VIBRATO", synVibNames[cycle(a + 64, 3, 6)]);
        break;
    }
}

void drawSynthOLED(Graphics &g) {
    Graphics::ScopedSaveState scope(g);
    g.addTransform(AffineTransform::translation(3677, 340));
    g.reduceClipRegion(0, 0, 286, 137);
    constexpr int ink = 0xff020609, light = 0xffc8e7f9;
    auto fill = [&](float x, float y, float w, float h, int colour = 0xffc8e7f9) {
        g.setColour(Colour((uint32)colour));
        g.fillRect(x, y, w, h);
    };
    auto line = [&](float x1, float y1, float x2, float y2) {
        g.setColour(Colour((uint32)light));
        g.drawLine(x1, y1, x2, y2, 2.f);
    };
    auto text = [&](String s, float y, float h = 27.f) { label(g, {6, y, 274, h}, s, h - 1, light); };
    auto header = [&](String s) {
        fill(3, 2, 280, 23);
        label(g, {6, 2, 274, 23}, s + "   " + String::charToString('A' + synLayer), 21, ink);
    };
    auto dial = [&](int i, String key, String value) {
        float x = 3.f + 96 * i;
        label(g, {x, 94, 88, 22}, value, 21, light);
        if (key.isNotEmpty()) {
            fill(x, 117, 88, 18);
            label(g, {x, 117, 88, 18}, key, 17, ink);
        }
    };
    fill(0, 0, 286, 137, ink);
    if (synPage == 190 && synP(80)) {
        const auto &cfg = edit.ext.layers[synLayer];
        const int ch = p.externChannels[synLayer].load();
        header("EXTERN");
        text(ch ? "MIDI CH  " + String(ch) : String("CHANNEL OFF"), 29, 29);
        auto bank = [](int n) { return n < 0 ? String("--") : String(n); };
        text("MSB  " + bank(cfg.msb) + "     LSB  " + bank(cfg.lsb), 61, 22);
        for (int j = 0; j < 2; ++j) {
            const int bit = 300 + 31 * j;
            const int n = meterValue(synP(bit, 7), synPerf() + bit + 7, 8, 127);
            dial(j, "CC " + String(cfg.cc[j]), String(n));
        }
        dial(2, "PROGRAM", String(synP(111, 7)));
        return;
    }
    int type = synV(2, 2), cat = synV(7, 3), item = synV(11, 6);
    String source = synP(0) ? synWave(item) : synSampleName(soundName(synUI()));
    if (source.isEmpty())
        source = "Select sound";
    if (synPage == 190) {
        if (!synP(0)) {
            auto file = pianoFile(synUI());
            int bank = synBankIndex(file);
            int pos = bank >= 0 ? synBanks[bank].files.indexOf(file) : -1;
            String folder = file != File{}                        ? file.getParentDirectory().getFileName()
                            : p.artistPanel().kinds[synUI()] == 8 ? "Built-in"
                                                                  : "Library 4";
            header(synList ? (synListCategories ? "CATEGORIES" : "SAMPLE LIST") : "SAMPLE LIBRARY");
            if (synList && pos >= 0) {
                const auto &files = synBanks[bank].files;
                for (int i = -1; i <= 1; ++i) {
                    String name;
                    if (synListCategories && bank + i >= 0 && bank + i < (int)synBanks.size())
                        name = synBanks[bank + i].name;
                    if (!synListCategories && pos + i >= 0 && pos + i < files.size())
                        name = synSampleName(files[pos + i].getFileNameWithoutExtension());
                    float y = 28.f + (i + 1) * 22;
                    if (!i)
                        fill(5, y, 276, 22);
                    label(g, {9, y, 268, 22}, name, 21, i ? light : ink);
                }
            } else {
                text(source, 32, 28);
                text(synInfo && file != File{} && file == synSizeFile ? synSize : folder, 64, 21);
            }
            dial(0, "BRIGHT", synSwitch(synV(346)));
            dial(1, "CAT", folder);
            dial(2, "SAMPLE",
                 pos < 0 ? "Browse" : String(pos + 1) + " (" + String(synBanks[bank].files.size()) + ")");
            return;
        }
        auto category = synCategory(type, cat);
        bool fm = type == 1 || type == 2;
        header(synList ? "WAVEFORM LIST" : "OSC WAVEFORM");
        if (synList) {
            for (int i = -1; i <= 1; ++i) {
                float y = 28.f + (i + 1) * 22;
                if (!i)
                    fill(5, y, 276, 22);
                label(g, {9, y, 268, 22}, synWave(item + i), 21, i ? light : ink);
            }
        } else {
            String c = category.name;
            String desc = fm                             ? "MOD"
                          : c == "SUPER" || c == "MULTI" ? "DETUNE"
                          : c == "SUB OSC"               ? "MIX"
                          : c == "SYNC"                  ? "SYNC"
                                                         : "OSC CTRL";
            bool fixed = type == 3 || c == "PURE" || c == "NOISE" || (c == "MISC" && item < 2);
            bool stack = c == "MULTI" || c == "SUPER";
            if (stack) {
                // The slanted stack is a symbol for detuned oscillators,
                // not a trace of the rendered stereo signal.
                int layers = c == "SUPER" ? 5 : item >= 4 ? 3 : 2;
                float spread = 3.f + 5.f * synV(17, 7) / 127;
                for (int i = 0; i < layers; ++i) {
                    float x = 207.f + i * spread, y = 56.f - .7f * i * spread;
                    line(x, y + 26, x, y);
                    if (c == "SUPER" && (item == 1 || item == 4)) {
                        line(x, y, x + 18, y);
                        line(x + 18, y, x + 18, y + 21);
                        line(x + 18, y + 21, x + 37, y + 21);
                    } else
                        line(x, y, x + 37, y + 21);
                }
            }
            float width = stack ? 191.f : 274.f;
            label(g, {6, 29, width, 32}, source, 29, light, Justification::centredLeft);
            label(g, {6, 64, width, 22}, fixed ? c : desc + "   " + synLevel(synV(17, 7)), 21, light,
                  Justification::centredLeft);
        }
        dial(0, "TYPE", synTypeNames[type]);
        dial(1, fm ? "ALGO" : "CAT", category.name);
        dial(2,
             type == 1   ? "PARTIAL"
             : type == 2 ? "PITCH"
                         : "WAVE",
             type == 1   ? (item ? String(item) : String("0.5"))
             : type == 2 ? synNumber(item - 12)
                         : String(item + 1) + " (" + String(category.count) + ")");
        return;
    }
    if (synPage == 175 || synPage == 177 || synPage == 178) {
        header(synPage == 175 ? "OSC ENVELOPE" : synPage == 177 ? "FILTER ENVELOPE" : "AMP ENVELOPE");
        int a = synV(synADR(), 7), d = synV(synADR() + 7, 7), r = synV(synADR() + 14, 7);
        float peak = 14.f + 70.f * a / 127, release = 268.f - 73.f * r / 127;
        float level = d == 127 ? 34.f : 82.f - 34.f * d / 126;
        fill(10, 87, 266, 1);
        fill(release, 29, 1, 58, 0xff476575);
        line(10, 86, peak, 34);
        line(peak, 34, peak + (release - peak) * .34f, 34 + (level - 34) * .68f);
        line(peak + (release - peak) * .34f, 34 + (level - 34) * .68f, release, level);
        line(release, level, 276, 86);
        dial(0, "ATTACK", synTime(a, 0));
        dial(1, "DECAY", synTime(d, 1));
        dial(2, "RELEASE", synTime(r, 2));
        return;
    }
    if (synPage == 195) {
        static constexpr const char *pages[] = {"ARPEGGIATOR", "PATTERN", "PATTERN EDIT", "PATTERN ACCENT",
                                                "PATTERN PAN"};
        header(pages[synArpPage]);
        dial(0, "PAGE", String(synArpPage + 1) + " / 5");
        if (!synArpPage) {
            static constexpr const char *directions[] = {"UP", "DOWN", "UP/DOWN", "RANDOM"};
            text(synArpModes[jmin(2, synP(128, 2))], 28, 32);
            text("RATE   " + synRate(false), 64, 22);
            dial(1, "DIRECTION", directions[synP(163, 2)]);
            dial(2, "ZIG ZAG", synSwitch(synP(165)));
        } else {
            int count = synLength(), pos = jmin(count - 1, synStep);
            float width = 268.f / count;
            for (int i = 0; i < count; ++i) {
                float x = 9.f + i * width;
                int gate = synP(synCell(2, i), 2), pan = synP(synCell(4, i), 2);
                if (i == pos && synArpPage != 1)
                    fill(x, 30, width - 2, 58, 0xff38556c);
                if (synP(synCell(3, i), 2) == 1)
                    fill(x + width * .5f - 3, 34, 5, 5);
                if (gate != 3)
                    fill(x, 47, gate == 0 ? width * .64f : gate == 2 ? width : width - 2, 15);
                label(g, {x, 65, width - 1, 22}, pan == 1 ? "L" : pan == 2 ? "R" : "-", 16, light);
            }
            if (synArpPage == 1) {
                int n = synPattern();
                dial(1, "PRESET", n < 0 ? "Custom" : synPatternNames[n]);
                dial(2, "LENGTH", String(count));
            } else {
                int val = synP(synCell(synArpPage, pos), 2);
                static constexpr const char *gateNames[] = {"Short", "Full", "Tie", "Rest"};
                dial(1, "POSITION", String(pos + 1));
                if (synArpPage == 2)
                    dial(2, "GATE", gateNames[val]);
                else if (synArpPage == 3)
                    dial(2, "ACCENT", synSwitch(val == 1));
                else
                    dial(2, "PAN", val == 1 ? "Left" : val == 2 ? "Right" : "Centre");
            }
        }
        return;
    }
    text(source, 31, 26);
    if (synPage == 173) {
        header("LFO WAVEFORM");
        text(synRate(true), 65, 22);
        dial(0, "WAVE", synLfoNames[jmin(4, synV(121, 3))]);
        dial(1, "DEST", synTargets[synV(119, 2)]);
        dial(2, "MOD AMT", synLevel(synV(156, 7)));
    } else if (synPage == 174) {
        static constexpr const char *modes[] = {"Natural", "No Dyn", "Fast+NoDyn", "Fast Atk"};
        header("OSC PITCH");
        text(synV(115) ? "ENV TO PITCH" : "ENV TO OSC CTRL", 65, 21);
        dial(0, "PITCH", synNumber(synSigned(synV(55, 6), 6)) + " st");
        dial(1, "FINE", synNumber(synSigned(synV(48, 7), 7)) + " ct");
        if (!synP(0))
            dial(2, "SAMPLE", modes[synV(117, 2)]);
    } else if (synPage == 176) {
        int drive = synV(277, 2);
        header("FILTER");
        text(synV(332) ? "FREQ   " + String(synV(213, 7)) : String("OFF"), 65, 21);
        dial(0, "TYPE", synFilterNames[jmin(5, synV(210, 3))]);
        dial(1, "KBD TRK", synTrackName());
        dial(2, "DRIVE", drive ? String(drive) : String("OFF"));
    } else if (synPage == 196) {
        header("VIBRATO");
        text(synVibNames[jmin(5, synP(64, 3))], 65, 21);
        dial(0, "RATE", synVibReadout(275));
        dial(1, "AMOUNT", synVibReadout(276));
        dial(2, "DLY TIME", synVibReadout(277));
    }
}

void paintSynth(Graphics &g) {
    drawSynthOLED(g);
    auto lamp = [&](int x, int y, bool enabled) {
        if (enabled)
            led(g, 3280.f + x, 255.f + y, red);
    };
    for (int id = 179; id <= 194; ++id) {
        int idx = synKnobIndex(id);
        if (idx < 0)
            continue;
        if (id != 192) {
            static constexpr int x[] = {384, 262, 522, 660, 808, 933, 1016, 838, 0, 1058};
            static constexpr int y[] = {523, 614, 630, 630, 630, 630, 513, 194, 0, 196};
            int m = synKnobBit(idx) + 7;
            if (editRead(m, 8) != 127 || editRead(m + 8, 8) != 127 || editRead(m + 16, 8) != 127)
                led(g, 3280.f + x[idx], 255.f + y[idx], green);
        }
    }
    lamp(46, 414, synP(63));
    lamp(145, 414, synP(58));
    lamp(46, 454, editRead(2855, 1));
    lamp(46, 527, !synP(126));
    lamp(146, 454, synP(127));
    lamp(146, 527, synP(131));
    lamp(715, 107, !synP(80) && !synP(0));
    lamp(715, 131, !synP(80) && synP(0));
    lamp(715, 206, synP(80));
    lamp(731, 265, synPage == 190);
    static constexpr int pageX[] = {257, 527, 664, 795, 908, 1134};
    if (synPage >= 173 && synPage <= 178)
        lamp(pageX[synPage - 173], 439, true);
    lamp(257, 513, editRead(2854, 1));
    lamp(795, 513, editRead(2852, 1));
    lamp(664, 513, synV(116));
    lamp(908, 513, synV(331));
    lamp(1146, 522, synV(208, 2) & 1);
    lamp(1191, 522, synV(208, 2) & 2);
    lamp(1167, 587, synP(298, 2) & 1);
    lamp(1167, 563, synP(298, 2) & 2);
    int target = synV(119, 2);
    lamp(424, 586, target == 1 || target == 3);
    lamp(424, 562, target == 2 || target == 3);
    lamp(268, 636, synV(124));
    lamp(1051, 555, synV(332));
    int mode = synP(128, 2);
    lamp(978, 148, mode == 0 || mode == 2);
    lamp(978, 111, mode == 1 || mode == 2);
    lamp(942, 217, synP(130));
    lamp(1159, 108, synPage == 195);
    lamp(1150, 220, editRead(2853, 1));
    lamp(838, 218, synP(166));
    lamp(836, 287, synP(70));
    lamp(836, 311, synP(69));
    lamp(836, 386, synP(71, 2) == 1);
    lamp(881, 386, synP(71, 2) == 2);
    lamp(922, 363, synP(73, 7) != 0);
    int vibrato = synP(64, 3);
    lamp(1159, 284, synPage == 196);
    lamp(1099, 317, vibrato == 1 || vibrato == 5);
    lamp(1099, 293, vibrato == 2 || vibrato == 4 || vibrato == 5);
    lamp(1099, 269, vibrato == 3 || vibrato == 4);
}
