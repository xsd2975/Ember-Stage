extern "C" void em_extern_key(Artist *, uint8 layer, uint8 pitch, uint8 velocity);
extern "C" void em_extern_clear(Artist *, uint8 layer);
extern "C" size_t em_extern_notes(const Artist *, const uint32 **);
extern "C" void em_tuning(Artist *, int8_t semitones, int8_t cents);

// Manual p. 63. These settings belong to each Program, independently of
// the three system MIDI channels. Only the verified .ns4p fields (enable,
// Program, CC levels and Morphs) live in SynthPerformance itself.
struct ExternSettings {
    enum Device { wheel = 1, pressure = 2, control = 4, swell = 8, volume = 16 };
    struct Layer {
        int velocity = 1;
        int msb = -1, lsb = -1;
        int cc[2]{2, 2};
        int devices = 31;
        bool sendOnLoad = false;
    };
    Layer layers[3];
    bool echo = false;

    void save(XmlElement &xml) const {
        xml.setAttribute("externEcho", echo);
        for (int i = 0; i < 3; ++i) {
            const String key = "extern" + String::charToString('A' + i);
            const auto &l = layers[i];
            xml.setAttribute(key + "Velocity", l.velocity);
            xml.setAttribute(key + "MSB", l.msb);
            xml.setAttribute(key + "LSB", l.lsb);
            xml.setAttribute(key + "CC1", l.cc[0]);
            xml.setAttribute(key + "CC2", l.cc[1]);
            xml.setAttribute(key + "Devices", l.devices);
            xml.setAttribute(key + "Send", l.sendOnLoad);
        }
    }
    void restore(const XmlElement &xml) {
        echo = xml.getBoolAttribute("externEcho");
        for (int i = 0; i < 3; ++i) {
            const String key = "extern" + String::charToString('A' + i);
            auto &l = layers[i];
            l.velocity = jlimit(0, 2, xml.getIntAttribute(key + "Velocity", 1));
            l.msb = jlimit(-1, 127, xml.getIntAttribute(key + "MSB", -1));
            l.lsb = jlimit(-1, 127, xml.getIntAttribute(key + "LSB", -1));
            l.cc[0] = jlimit(0, 119, xml.getIntAttribute(key + "CC1", 2));
            l.cc[1] = jlimit(0, 119, xml.getIntAttribute(key + "CC2", 2));
            l.devices = xml.getIntAttribute(key + "Devices", 31) & 31;
            l.sendOnLoad = xml.getBoolAttribute(key + "Send");
        }
    }
};
