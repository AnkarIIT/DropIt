/* PairDrop native WebRTC peer (C++).
 *
 * Two backends behind the same C ABI (see native/include/pairdrop.h):
 *
 * 1. Loopback (default, PD_WITH_LIBDATACHANNEL unset): two pd_peer objects
 *    linked in-process. This proves the Rust<->C++<->Assembly ABI in CI
 *    without a WebRTC stack. It is NOT a network transport.
 *
 * 2. libdatachannel (PD_WITH_LIBDATACHANNEL=1): real C++ PeerConnection /
 *    DataChannel from the libdatachannel library. Signalling (SDP/ICE
 *    exchange) stays in Rust over the WebSocket signalling server; this
 *    class only owns the PeerConnection. Build:
 *        PD_WITH_LIBDATACHANNEL=1 cargo build
 *    with libdatachannel installed (headers under <rtc/rtc.hpp>).
 *
 * Native app<->app transfers over the LAN use the Rust TCP/QUIC transport
 * in crates/core (much faster than SCTP for huge files); this peer is for
 * cross-network and browser<->native paths where WebRTC is the only option.
 */

#ifdef PD_WITH_LIBDATACHANNEL
#include <rtc/rtc.hpp>
#endif

#include "pairdrop.h"

#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>
#include <utility>
#include <vector>

namespace {

class PeerSession {
public:
    explicit PeerSession(bool loopback)
        : loopback_(loopback),
          state_(PD_PEER_NEW),
          on_message_(nullptr),
          on_state_(nullptr),
          user_(nullptr),
          link_(nullptr) {
#ifdef PD_WITH_LIBDATACHANNEL
        if (!loopback_) {
            pc_ = std::make_shared<rtc::PeerConnection>();
            auto dc = pc_->createDataChannel("pairdrop");
            dc->onOpen([this]() { set_state(PD_PEER_OPEN); });
            dc->onMessage([this](const rtc::message_variant &data) {
                deliver(data);
            });
            dc_ = dc;
        }
#endif
    }

    void set_callbacks(pd_peer_on_message_cb on_message,
                       pd_peer_on_state_cb on_state, void *user) {
        std::lock_guard<std::mutex> lock(mutex_);
        on_message_ = on_message;
        on_state_ = on_state;
        user_ = user;
    }

    void set_state(int state) {
        pd_peer_on_state_cb cb = nullptr;
        void *user = nullptr;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            state_ = state;
            cb = on_state_;
            user = user_;
        }
        if (cb) cb(user, state);
    }

    bool is_loopback() const { return loopback_; }

    int state() {
        std::lock_guard<std::mutex> lock(mutex_);
        return state_;
    }

    const char *backend_name() const {
#ifdef PD_WITH_LIBDATACHANNEL
        return loopback_ ? "loopback" : "libdatachannel";
#else
        return loopback_ ? "loopback" : "libdatachannel/missing";
#endif
    }

    /* Loopback wiring (test backend only). */
    void link_to(PeerSession *other) {
        std::lock_guard<std::mutex> lock(mutex_);
        link_ = other;
    }

    int send(const uint8_t *data, size_t len) {
#ifdef PD_WITH_LIBDATACHANNEL
        if (!loopback_) {
            if (!dc_ || !dc_->isOpen()) return -2;
            dc_->send(reinterpret_cast<const std::byte *>(data),
                      len);
            return 0;
        }
#endif
        PeerSession *target = nullptr;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (state_ != PD_PEER_OPEN || !link_) return -2;
            target = link_;
        }
        if (!target->deliver_bytes(data, len)) return -2;
        return 0;
    }

private:
    bool deliver_bytes(const uint8_t *data, size_t len) {
        pd_peer_on_message_cb cb = nullptr;
        void *user = nullptr;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (state_ != PD_PEER_OPEN) return false;
            cb = on_message_;
            user = user_;
        }
        if (cb) cb(user, data, len);
        return true;
    }

#ifdef PD_WITH_LIBDATACHANNEL
    void deliver(const rtc::message_variant &data) {
        if (std::holds_alternative<std::string>(data)) {
            const auto &s = std::get<std::string>(data);
            deliver_bytes(reinterpret_cast<const uint8_t *>(s.data()),
                          s.size());
        } else {
            const auto &b = std::get<std::vector<std::byte>>(data);
            deliver_bytes(reinterpret_cast<const uint8_t *>(b.data()),
                          b.size());
        }
    }
    std::shared_ptr<rtc::PeerConnection> pc_;
    std::shared_ptr<rtc::DataChannel> dc_;
#endif

    bool loopback_;
    int state_;
    pd_peer_on_message_cb on_message_;
    pd_peer_on_state_cb on_state_;
    void *user_;
    PeerSession *link_;
    std::mutex mutex_;
};

} // namespace

extern "C" {

pd_peer_t *pd_peer_create(int loopback) {
    return reinterpret_cast<pd_peer_t *>(new PeerSession(loopback != 0));
}

void pd_peer_destroy(pd_peer_t *peer) {
    delete reinterpret_cast<PeerSession *>(peer);
}

void pd_peer_set_callbacks(pd_peer_t *peer,
                           pd_peer_on_message_cb on_message,
                           pd_peer_on_state_cb on_state, void *user) {
    if (!peer) return;
    reinterpret_cast<PeerSession *>(peer)->set_callbacks(on_message,
                                                          on_state, user);
}

int pd_peer_link_loopback(pd_peer_t *a, pd_peer_t *b) {
    if (!a || !b) return -1;
    auto *pa = reinterpret_cast<PeerSession *>(a);
    auto *pb = reinterpret_cast<PeerSession *>(b);
    pa->link_to(pb);
    pb->link_to(pa);
    pd_peer_on_state_cb dummy = nullptr;
    (void)dummy;
    pa->set_state(PD_PEER_OPEN);
    pb->set_state(PD_PEER_OPEN);
    return 0;
}

int pd_peer_send(pd_peer_t *peer, const uint8_t *data, size_t len) {
    if (!peer || (!data && len > 0)) return -1;
#ifdef PD_WITH_LIBDATACHANNEL
    (void)0;
#else
    if (!reinterpret_cast<PeerSession *>(peer)->is_loopback()) {
        /* No WebRTC backend compiled in: fail loudly, never fake success. */
        return -3;
    }
#endif
    return reinterpret_cast<PeerSession *>(peer)->send(data, len);
}

int pd_peer_state(pd_peer_t *peer) {
    return peer ? reinterpret_cast<PeerSession *>(peer)->state()
                : PD_PEER_CLOSED;
}

const char *pd_peer_backend_name(pd_peer_t *peer) {
    return peer ? reinterpret_cast<PeerSession *>(peer)->backend_name()
                : "none";
}

} // extern "C"
