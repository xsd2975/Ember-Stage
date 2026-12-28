// Included inside Piano. A tail owns its voice pool, effects, clock and the
// input keys that actually reached that Program. No audio-thread allocation.
struct Tail {
    Artist *voice{};
    bool active{};
    uint16 keys[128]{};
    int held{};
    int64 released{}, quiet{};
    unsigned order{};
    float space{}, last[4]{};
    OutputRoutes outputs{};
    uint16 sustain{}, sostenuto{};
    bool waiting() const { return held || sustain || sostenuto; }
};
Tail tails[2];
Tail *audition = nullptr;
ProgramPanel auditionPanel{};
float auditionParams[6]{};
bool auditionPlayed = false;

void releaseAudition() {
    if (!audition)
        return;
    if (auditionPlayed)
        em_retire(audition->voice);
    else {
        audition->active = false;
        tailsFinished = true;
    }
    audition = nullptr;
    auditionPlayed = false;
}
std::atomic<bool> tailsFinished{false};
uint16 currentKeys[128]{};
uint8 sustainValue{}, sostenutoValue{}, softValue{};
uint16 sustainChannels{}, sostenutoChannels{};
bool played{};
float lastSpace{}, residual[4]{};
OutputRoutes lastOutputs{};
int residualFrames{};
unsigned tailOrder{};

void cancelTails() {
    if (audition && previewState != Preview::ready)
        releaseAudition();
    for (auto &t : tails)
        if (&t == audition) {
            em_program_event(t.voice, 176, 120, 0);
            std::fill_n(t.keys, 128, 0);
            t.held = 0;
            t.sustain = t.sostenuto = auditionPlayed = false;
            std::fill_n(t.last, 4, 0.f);
        } else if (t.active) {
            t.active = false;
            tailsFinished = true;
        }
    std::fill_n(currentKeys, 128, 0);
    played = false;
    sustainValue = sostenutoValue = softValue = 0;
    sustainChannels = sostenutoChannels = 0;
    residualFrames = 0;
}

// The loader takes retired pointers under the callback lock, then releases
// sample references and delay memory without holding either processor lock.
bool reclaimTails() {
    Artist *retired[2]{};
    bool any = false;
    {
        const ScopedLock audio(getCallbackLock());
        for (int i = 0; i < 2; ++i) {
            auto &t = tails[i];
            if (t.active)
                any = true;
            else
                std::swap(retired[i], t.voice);
        }
        tailsFinished = false;
    }
    for (auto *v : retired)
        em_drop_program(v);
    return any;
}

Tail &reserveTail(Artist *&old) {
    // Prefer a free slot, then an unheld release, then the oldest sound.
    auto priority = [](const Tail &t) { return !t.active ? 0 : t.waiting() ? 2 : 1; };
    auto &t = *std::min_element(std::begin(tails), std::end(tails), [&](auto &a, auto &b) {
        return priority(a) == priority(b) ? a.order < b.order : priority(a) < priority(b);
    });
    if (t.active) {
        // Even a third rapid switch must not cut straight to zero.
        for (int c = 0; c < 4; ++c)
            residual[c] = t.last[c] + (residualFrames ? residual[c] : 0.f);
        residualFrames = jmax(1, roundToInt(rate * 0.004));
    }
    auto *out = t.voice;
    t = {};
    t.voice = old;
    old = out; // freed by work() after leaving the callback lock
    t.active = true;
    t.space = lastSpace;
    t.outputs = lastOutputs;
    t.order = ++tailOrder;
    t.sustain = sustainChannels;
    t.sostenuto = sostenutoChannels;
    return t;
}

void transition(Artist *&old) {
    releaseAudition();
    em_follow_controls(artist, old, sustainValue, sostenutoValue, softValue);
    if (!played)
        return;
    em_retire(old);
    auto &t = reserveTail(old);
    for (int i = 0; i < 128; ++i) {
        t.keys[i] = currentKeys[i];
        t.held += std::popcount(currentKeys[i]);
        currentKeys[i] = 0;
    }
    played = false;
}

// Return false for a release that does not belong to the foreground.
// In particular, an unmatched organ key-up can otherwise latch on sustain.
bool tailEvent(uint8 status, uint8 k, uint8 v, bool local = false) {
    const int kind = status & 240;
    if (kind == 128 || kind == 144) {
        const uint16 bit = (uint16)(1u << (status & 15));
        // A same-channel retrigger releases the old owner. Other channels
        // keep holding the same pitch independently.
        for (auto &t : tails)
            if (t.active && (t.keys[k] & bit)) {
                em_program_event(t.voice, 128 | (status & 15), k, 0);
                t.keys[k] &= (uint16)~bit;
                --t.held;
            }
        if (kind == 144 && v) {
            if (audition) {
                if (currentKeys[k] & bit) {
                    em_program_event(artist, 128 | (status & 15), k, 0);
                    currentKeys[k] &= (uint16)~bit;
                }
                audition->keys[k] |= bit;
                ++audition->held;
                auditionPlayed = true;
                (local ? em_local_event : em_program_event)(audition->voice, status, k, v);
                return false;
            }
            currentKeys[k] |= bit;
            played = true;
        } else {
            if (!(currentKeys[k] & bit))
                return false;
            currentKeys[k] &= (uint16)~bit;
        }
    } else if (kind == 176) {
        if (k == 120 || k == 123) {
            cancelTails();
            return true;
        }
        if (k == 67)
            softValue = v;
        if (k != 64 && k != 66) {
            if (audition)
                em_program_event(audition->voice, status, k, v);
            return true;
        }
        (k == 64 ? sustainValue : sostenutoValue) = v;
        const auto bit = (uint16)(1u << (status & 15));
        auto &channels = k == 64 ? sustainChannels : sostenutoChannels;
        channels = v >= 64 ? channels | bit : channels & ~bit;
        for (auto &t : tails) {
            if (!t.active || (&t != audition && !t.waiting()))
                continue;
            auto &down = k == 64 ? t.sustain : t.sostenuto;
            // A new pedal gesture can only latch keys that are still held.
            if (&t != audition && !down && !t.held)
                continue;
            down = v >= 64 ? down | bit : down & ~bit;
            em_program_event(t.voice, status, k, v);
        }
    } else if (kind == 224 && audition) {
        em_program_event(audition->voice, status, k, v);
    } else if (status == 0xf2 || status == 0xf8 || status == 0xfa || status == 0xfb || status == 0xfc) {
        for (auto &t : tails)
            if (t.active)
                em_program_event(t.voice, status, k, v);
    }
    return true;
}

void mixTails(float *const *channels, int n, float volume, bool quad) {
    for (int i = 0; i < n && residualFrames; ++i, --residualFrames) {
        const auto factor = (residualFrames - 1.f) / residualFrames;
        for (int c = 0; c < 4; ++c) {
            channels[c][i] += residual[c];
            residual[c] *= factor;
        }
    }
    for (auto &t : tails) {
        if (!t.active)
            continue;
        float data[4][512];
        float *dest[] = {data[0], data[1], data[2], data[3]};
        em_mix_outputs(t.voice, dest, n, volume, t.space, t.outputs.data(), quad, renderPool.get());
        float peak = 0;
        const int64 stop = (int64)(rate * 30.);
        const float invFade = 20.f / (float)rate;
        for (int i = 0; i < n; ++i) {
            const float gain = jlimit(0.f, 1.f, float(stop - t.released - i) * invFade);
            for (int c = 0; c < 4; ++c) {
                t.last[c] = gain * dest[c][i];
                channels[c][i] += t.last[c];
                peak = jmax(peak, std::abs(t.last[c]));
            }
        }
        if (&t == audition || t.waiting())
            continue;
        t.released += n;
        // Wait longer than the longest delay tap (1.416 s) before deciding
        // the return is silent. Bound runaway feedback after the last release.
        t.quiet = peak < 1.e-6f ? t.quiet + n : 0;
        if (t.quiet > rate * 1.6 || t.released >= stop) {
            t.active = false;
            tailsFinished = true;
        }
    }
}
