// Output Menu, manual p. 59. Index order matches the six post-FX strips,
// followed by their one shared rotary return.
using OutputRoutes = std::array<uint8, 7>;
constexpr OutputRoutes defaultRoutes{0, 0, 7, 0, 7, 7, 8};
struct OutputSettings {
    static constexpr int follow = 7, automatic = 8;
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
    void save(XmlElement &xml) const {
        xml.setAttribute("outputPerProgram", perProgram.load());
        for (int i = 0; i < 7; i++)
            xml.setAttribute("globalOut" + String(i), global[i].load());
        for (int i = 0; i < 4; i++)
            xml.setAttribute("busOut" + String(i), buses[i].load());
    }
    void restore(const XmlElement &xml) {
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
