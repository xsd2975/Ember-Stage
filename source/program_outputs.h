// Output Menu, manual p. 59. Index order matches the six post-FX strips,
// followed by their one shared rotary return.
using OutputRoutes = std::array<uint8, 7>;
constexpr OutputRoutes defaultRoutes{0, 0, 7, 0, 7, 7, 8};
struct OutputSettings {
    static constexpr int follow = 7, automatic = 8;
    static constexpr int gainRangeDb = 24;
    std::atomic<int> gainDb{0};
    std::atomic<bool> limiter{true};
    std::atomic<bool> perProgram{false};
    std::atomic<int> global[7]{{0}, {0}, {7}, {0}, {7}, {7}, {8}};
    std::atomic<int> buses[4]{{0}, {1}, {4}, {5}};
    static int validate(int i, int v, bool local) {
        if ((v >= 0 && v < (local ? 4 : 7)) || (v == follow && defaultRoutes[i] >= follow) ||
            (v == automatic && i == 6))
            return v;
        return defaultRoutes[i];
    }
    OutputRoutes resolve(const OutputRoutes &saved) const {
        OutputRoutes out{};
        bool local = perProgram.load();
        for (int i = 0; i < 7; i++) {
            int v = local ? saved[i] : global[i].load();
            if (v == follow)
                out[i] = out[i == 6 ? 0 : i - 1];
            else
                out[i] = (uint8)(local && v < 4 ? buses[v].load() : v);
        }
        return out;
    }
    // User defaults apply only at construction. Restoring a project always
    // takes precedence, including the factory values for older projects.
    static File defaultsFile() {
#ifdef EMBER_PANEL_TEST
        static TemporaryFile isolated(".xml");
        return isolated.getFile();
#else
        return File::getSpecialLocation(File::userApplicationDataDirectory)
            .getChildFile("Ember Stage/Output Defaults.xml");
#endif
    }
    void saveLevel(XmlElement &xml) const {
        xml.setAttribute("outputGainDb", gainDb.load());
        xml.setAttribute("outputLimiter", limiter.load());
    }
    bool saveAsDefault() const {
        XmlElement xml("EmberOutputDefaults");
        saveLevel(xml);
        const auto file = defaultsFile();
        return file.getParentDirectory().createDirectory().wasOk() && xml.writeTo(file);
    }
    void loadDefaults() {
        const auto file = defaultsFile();
        if (!file.existsAsFile() || file.getSize() > 4096)
            return;
        auto xml = XmlDocument::parse(file);
        if (!xml || !xml->hasTagName("EmberOutputDefaults"))
            return;
        const int db = xml->getIntAttribute("outputGainDb");
        const auto enabled = xml->getStringAttribute("outputLimiter");
        if (db < -gainRangeDb || db > gainRangeDb || xml->getStringAttribute("outputGainDb") != String(db) ||
            (enabled != "0" && enabled != "1"))
            return;
        gainDb = db;
        limiter = enabled == "1";
    }
    void save(XmlElement &xml) const {
        saveLevel(xml);
        xml.setAttribute("outputPerProgram", perProgram.load());
        for (int i = 0; i < 7; i++)
            xml.setAttribute("globalOut" + String(i), global[i].load());
        for (int i = 0; i < 4; i++)
            xml.setAttribute("busOut" + String(i), buses[i].load());
    }
    void restore(const XmlElement &xml) {
        gainDb = jlimit(-gainRangeDb, gainRangeDb, xml.getIntAttribute("outputGainDb", 0));
        limiter = xml.getBoolAttribute("outputLimiter", true);
        constexpr int defaults[] = {0, 1, 4, 5};
        for (int i = 0; i < 7; i++)
            global[i] = validate(i, xml.getIntAttribute("globalOut" + String(i), -1), false);
        for (int i = 0; i < 4; i++) {
            int v = xml.getIntAttribute("busOut" + String(i), -1);
            buses[i] = isPositiveAndBelow(v, 7) ? v : defaults[i];
        }
        perProgram = xml.getBoolAttribute("outputPerProgram");
    }
};

// One envelope for all host outputs, after summing the current Program and tails.
class OutputStage {
    SmoothedValue<float, ValueSmoothingTypes::Multiplicative> gain{1.f};
    SmoothedValue<float> wet{1.f};
    bool firstBlock = true;
    int lastDb = 0;

    static float limit(float x) {
        // Original soft knee above -0.92 dBFS.
        const float over = std::abs(x) - .9f;
        return over <= 0.f ? x : std::copysign(.9f + over / (1.f + 10.f * over), x);
    }

public:
    void reset(double rate) {
        gain.reset(rate, .015);
        wet.reset(rate, .005);
        firstBlock = true;
    }

    void process(AudioBuffer<float> &buffer, int channels, const OutputSettings &settings) {
        const int db = settings.gainDb.load(std::memory_order_relaxed);
        const bool enabled = settings.limiter.load(std::memory_order_relaxed);
        if (firstBlock) {
            gain.setCurrentAndTargetValue(Decibels::decibelsToGain(float(db)));
            wet.setCurrentAndTargetValue(enabled ? 1.f : 0.f);
            firstBlock = false;
        } else {
            if (db != lastDb)
                gain.setTargetValue(Decibels::decibelsToGain(float(db)));
            wet.setTargetValue(enabled ? 1.f : 0.f);
        }
        lastDb = db;
        const int n = buffer.getNumSamples();
        auto data = buffer.getArrayOfWritePointers();
        int i = 0;
        for (; i < n && (gain.isSmoothing() || wet.isSmoothing()); ++i) {
            const float g = gain.getNextValue(), mix = wet.getNextValue();
            for (int c = 0; c < channels; ++c) {
                const float x = data[c][i] * g;
                data[c][i] = mix == 1.f ? limit(x) : x + mix * (limit(x) - x);
            }
        }
        if (i == n || (!enabled && db == 0))
            return;
        const float g = gain.getCurrentValue();
        for (int c = 0; c < channels; ++c) {
            if (!enabled)
                FloatVectorOperations::multiply(data[c] + i, g, n - i);
            else
                for (int j = i; j < n; ++j)
                    data[c][j] = limit(data[c][j] * g);
        }
    }
};
