// use anyhow::{Context, Result};
// use axum::{
//     extract::{
//         ws::{Message, WebSocket, WebSocketUpgrade},
//         State,
//     },
//     response::IntoResponse,
//     routing::get,
//     Router,
// };
// use bytes::Bytes;
// use ffmpeg_next as ffmpeg;
// use ffmpeg_next::{
//     codec, dictionary::Owned as AvDict, format, frame, media, packet,
//     software::scaling::{context::Context as SwsContext, flag::Flags as SwsFlags},
//     util::format::pixel::Pixel,
//     Rational,
// };
// use serde::{Deserialize, Serialize};
// use std::{sync::Arc, time::Duration};
// use tokio::sync::broadcast;
// use tracing::{error, info};
// use uuid::Uuid;
// use webrtc::{
//     api::{
//         interceptor_registry::register_default_interceptors,
//         media_engine::{MediaEngine, MIME_TYPE_H264},
//         APIBuilder,
//     },
//     ice_transport::ice_server::RTCIceServer,
//     interceptor::registry::Registry,
//     media::Sample,
//     peer_connection::{
//         configuration::RTCConfiguration,
//         peer_connection_state::RTCPeerConnectionState,
//         sdp::session_description::RTCSessionDescription,
//     },
//     // 修正：正确的 RtpCodecType 路径
//     rtp_transceiver::rtp_codec::{
//         RTCRtpCodecCapability, RTCRtpCodecParameters, RTPCodecType,
//     },
//     track::track_local::{track_local_static_sample::TrackLocalStaticSample, TrackLocal},
// };

// /// 修改为你的摄像头名称（通过 ffmpeg -list_devices 查询）
// /// 例如: "Integrated Camera" 或 "USB2.0 HD UVC WebCam"
// const CAMERA_NAME: &str = "USB2.0 PC CAMERA";

// // ==================== 信令消息 ====================

// #[derive(Debug, Serialize, Deserialize, Clone)]
// #[serde(tag = "type", rename_all = "snake_case")]
// enum SignalMsg {
//     Offer { sdp: String },
//     Answer { sdp: String },
//     IceCandidate {
//         candidate: String,
//         sdp_mid: Option<String>,
//         sdp_m_line_index: Option<u16>,
//     },
// }

// // ==================== 应用状态 ====================

// struct AppState {
//     frame_tx: broadcast::Sender<Bytes>,
//     api: webrtc::api::API,
//     config: RTCConfiguration,
// }

// // ==================== 主函数 ====================

// #[tokio::main]
// async fn main() -> Result<()> {
//     tracing_subscriber::fmt::init();
//     ffmpeg::init().context("FFmpeg init 失败，检查 FFMPEG_DIR 环境变量")?;

//     let (frame_tx, _) = broadcast::channel::<Bytes>(4);

//     // ---- 构建 WebRTC API ----
//     let mut me = MediaEngine::default();
//     me.register_codec(
//         RTCRtpCodecParameters {
//             capability: RTCRtpCodecCapability {
//                 mime_type: MIME_TYPE_H264.to_owned(),
//                 clock_rate: 90000,
//                 channels: 0,
//                 sdp_fmtp_line:
//                     "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42001f"
//                         .to_owned(),
//                 rtcp_feedback: vec![],
//             },
//             payload_type: 102,
//             ..Default::default()
//         },
//         RTPCodecType::Video, // ✅ 修正：RtpCodecType 已在 use 中正确引入
//     )?;

//     let mut registry = Registry::new();
//     registry = register_default_interceptors(registry, &mut me)?;
//     let api = APIBuilder::new()
//         .with_media_engine(me)
//         .with_interceptor_registry(registry)
//         .build();

//     let config = RTCConfiguration {
//         ice_servers: vec![RTCIceServer {
//             urls: vec!["stun:stun.l.google.com:19302".to_owned()],
//             ..Default::default()
//         }],
//         ..Default::default()
//     };

//     let state = Arc::new(AppState {
//         frame_tx: frame_tx.clone(),
//         api,
//         config,
//     });

//     let tx_clone = frame_tx.clone();
//     std::thread::spawn(move || {
//         if let Err(e) = capture_and_encode(tx_clone) {
//             error!("采集线程错误: {:?}", e);
//         }
//     });

//     let app = Router::new()
//         .route("/ws", get(ws_handler))
//         .route("/", get(serve_index))
//         .with_state(state);

//     let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
//     info!("✅ 信令服务器已启动: http://localhost:8080");
//     axum::serve(listener, app).await?;
//     Ok(())
// }

// async fn serve_index() -> impl IntoResponse {
//     axum::response::Html(include_str!("../index.html"))
// }

// // ==================== 采集 + 编码 ====================

// fn capture_and_encode(tx: broadcast::Sender<Bytes>) -> Result<()> {
//     // ✅ 修正：ffmpeg-next 7.x 正确的 dshow 打开方式
//     // 用 format::input_with_dictionary，在 URL 前加 "dshow://" 或通过 AVFormatContext 设置
//     // ffmpeg-next 7.x 的正确 API 是直接用 format::input_with_dictionary
//     // URL 格式: "video=摄像头名称"，format context 通过 option 指定输入格式

//     let camera_url = format!("video={}", CAMERA_NAME);

//     // 构造输入选项，包含格式名
//     let mut opts = AvDict::new();
//     opts.set("framerate", "30");
//     opts.set("video_size", "640x480");
//     // 注意：dshow 格式通过 ffmpeg_next::format::input_with_dictionary 时
//     // 需要在 URL 中指明，或用 AVInputFormat。
//     // ffmpeg-next 7.x 推荐做法：直接设置 format_name 在 opts 里不行，
//     // 改用 ffmpeg_next::format::input_with_dictionary 并在 url 前加格式前缀

//     // ffmpeg-next 7.x 实际可用 API：
//     // format::input(&url) 或 format::input_with_dictionary(&url, dict)
//     // 对于 dshow，需要通过 unsafe AVFormatContext 设置 iformat
//     // 最简单可靠方式：用 ffmpeg_next::format::input_with_dictionary
//     // 并把 format 写入 url 中（ffmpeg 支持 "dshow://video=xxx" 形式，但实测不稳）
//     // ✅ 最可靠方式：通过 unsafe 设置 iformat

//     unsafe { open_dshow_camera(&camera_url, opts, tx) }
// }

// /// 通过 unsafe FFI 直接设置 dshow 输入格式，这是 ffmpeg-next 7.x 打开 dshow 的可靠方法
// unsafe fn open_dshow_camera(
//     camera_url: &str,
//     mut opts: AvDict,
//     tx: broadcast::Sender<Bytes>,
// ) -> Result<()> {
//     use ffmpeg_next::ffi;
//     use std::ffi::CString;

//     // 找 dshow 输入格式
//     let dshow_name = CString::new("dshow").unwrap();
//     let ifmt = ffi::av_find_input_format(dshow_name.as_ptr());
//     if ifmt.is_null() {
//         anyhow::bail!("找不到 dshow 格式，确认 FFmpeg 为 Windows 版本");
//     }

//     // 打开输入
//     let url = CString::new(camera_url).unwrap();
//     let mut ps: *mut ffi::AVFormatContext = std::ptr::null_mut();
//     let mut raw_opts = opts.as_mut_ptr();

//     let ret = ffi::avformat_open_input(
//         &mut ps,
//         url.as_ptr(),
//         ifmt,
//         &mut raw_opts,
//     );

//     if ret < 0 {
//         anyhow::bail!(
//             "打开摄像头失败 ({}): {}\n请先运行: ffmpeg -list_devices true -f dshow -i dummy",
//             ret,
//             camera_url
//         );
//     }

//     // 包装为 ffmpeg-next 的 Input
//     let mut ictx = format::context::Input::wrap(ps);
//     // avformat_find_stream_info 已在 open_input 内部调用，无需再次调用

//     // 找视频流
//     let video_idx = ictx
//         .streams()
//         .best(media::Type::Video)
//         .context("没有视频流")?
//         .index();

//     // 解码器
//     let dec_params = ictx.stream(video_idx).unwrap().parameters();
//     let dec_codec_ctx = codec::context::Context::from_parameters(dec_params)?;
//     let mut decoder = dec_codec_ctx.decoder().video()?;

//     let src_w = decoder.width();
//     let src_h = decoder.height();
//     let src_fmt = decoder.format();
//     info!("摄像头: {}x{} 格式: {:?}", src_w, src_h, src_fmt);

//     // libx264 编码器
//     let enc_codec = ffmpeg_next::encoder::find_by_name("libx264")
//         .context("libx264 未找到，确认 FFmpeg 为 GPL 版本")?;
//     let mut enc_ctx = codec::context::Context::new_with_codec(enc_codec);
//     let mut enc_video = enc_ctx.encoder().video()?;

//     enc_video.set_width(src_w);
//     enc_video.set_height(src_h);
//     enc_video.set_format(Pixel::YUV420P);
//     enc_video.set_time_base(Rational::new(1, 90000));
//     enc_video.set_frame_rate(Some(Rational::new(30, 1)));
//     enc_video.set_bit_rate(2_000_000);

//     let mut enc_opts = AvDict::new();
//     enc_opts.set("preset", "ultrafast");
//     enc_opts.set("tune", "zerolatency");
//     enc_opts.set("profile", "baseline");
//     enc_opts.set("g", "60");
//     enc_opts.set("bf", "0");

//     let mut encoder = enc_video.open_with(enc_opts)?;

//     // 像素格式转换
//     let mut sws = SwsContext::get(
//         src_fmt, src_w, src_h,
//         Pixel::YUV420P, src_w, src_h,
//         SwsFlags::BILINEAR,
//     )?;

//     let mut dec_frame = frame::Video::empty();
//     let mut yuv_frame = frame::Video::new(Pixel::YUV420P, src_w, src_h);
//     let mut pts: i64 = 0;
//     let pts_step: i64 = 90000 / 30;

//     info!("开始采集...");

//     for (stream, packet) in ictx.packets() {
//         if stream.index() != video_idx {
//             continue;
//         }
//         decoder.send_packet(&packet)?;
//         while decoder.receive_frame(&mut dec_frame).is_ok() {
//             sws.run(&dec_frame, &mut yuv_frame)?;
//             yuv_frame.set_pts(Some(pts));
//             pts += pts_step;

//             encoder.send_frame(&yuv_frame)?;
//             let mut enc_pkt = packet::Packet::empty();
//             while encoder.receive_packet(&mut enc_pkt).is_ok() {
//                 if let Some(data) = enc_pkt.data() {
//                     let _ = tx.send(Bytes::copy_from_slice(data));
//                 }
//             }
//         }
//     }

//     Ok(())
// }

// // ==================== WebSocket 信令处理 ====================

// async fn ws_handler(
//     ws: WebSocketUpgrade,
//     State(state): State<Arc<AppState>>,
// ) -> impl IntoResponse {
//     ws.on_upgrade(|socket| handle_peer(socket, state))
// }

// async fn handle_peer(mut socket: WebSocket, state: Arc<AppState>) {
//     let id = Uuid::new_v4();
//     info!("新订阅者: {}", id);

//     let video_track = Arc::new(TrackLocalStaticSample::new(
//         RTCRtpCodecCapability {
//             mime_type: MIME_TYPE_H264.to_owned(),
//             clock_rate: 90000,
//             sdp_fmtp_line:
//                 "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42001f"
//                     .to_owned(),
//             ..Default::default()
//         },
//         format!("video-{}", id),
//         "webrtc-cam".to_owned(),
//     ));

//     let pc = match state.api.new_peer_connection(state.config.clone()).await {
//         Ok(p) => Arc::new(p),
//         Err(e) => { error!("创建PC失败: {}", e); return; }
//     };

//     let track: Arc<dyn TrackLocal + Send + Sync> = video_track.clone();
//     if let Err(e) = pc.add_track(track).await {
//         error!("add_track 失败: {}", e); return;
//     }

//     pc.on_peer_connection_state_change(Box::new(move |s: RTCPeerConnectionState| {
//         info!("[{}] 状态: {:?}", id, s);
//         Box::pin(async {})
//     }));

//     let offer = match pc.create_offer(None).await {
//         Ok(o) => o,
//         Err(e) => { error!("create_offer 失败: {}", e); return; }
//     };
//     if let Err(e) = pc.set_local_description(offer).await {
//         error!("set_local_description 失败: {}", e); return;
//     }

//     tokio::time::sleep(Duration::from_millis(300)).await;
//     let local_desc = pc.local_description().await.unwrap();
//     let offer_msg = serde_json::to_string(&SignalMsg::Offer { sdp: local_desc.sdp }).unwrap();
//     if socket.send(Message::Text(offer_msg)).await.is_err() { return; }

//     loop {
//         match socket.recv().await {
//             Some(Ok(Message::Text(text))) => {
//                 if let Ok(SignalMsg::Answer { sdp }) = serde_json::from_str(&text) {
//                     let answer = RTCSessionDescription::answer(sdp).unwrap();
//                     if let Err(e) = pc.set_remote_description(answer).await {
//                         error!("set_remote_description 失败: {}", e); return;
//                     }
//                     info!("✅ [{}] 连接建立", id);
//                     break;
//                 }
//             }
//             None | Some(Err(_)) => return,
//             _ => {}
//         }
//     }

//     let mut frame_rx = state.frame_tx.subscribe();
//     let track_clone = video_track.clone();
//     let push_task = tokio::spawn(async move {
//         loop {
//             match frame_rx.recv().await {
//                 Ok(data) => {
//                     let sample = Sample {
//                         data,
//                         duration: Duration::from_millis(33),
//                         ..Default::default()
//                     };
//                     if track_clone.write_sample(&sample).await.is_err() { break; }
//                 }
//                 Err(broadcast::error::RecvError::Lagged(_)) => {}
//                 Err(_) => break,
//             }
//         }
//     });

//     while let Some(Ok(_)) = socket.recv().await {}
//     push_task.abort();
//     let _ = pc.close().await;
//     info!("[{}] 断开", id);
// }
/*!
 * streamer: FFmpeg dshow采集 → libx264编码 → WebRTC推流
 *           内置 axum WebSocket 信令服务器 ws://localhost:8080
 *
 * 编译前（PowerShell）:
 *   $env:FFMPEG_DIR    = "D:\Program Files\ffmpeg-n7.1-latest-win64-gpl-shared-7.1"
 *   $env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
 *   cargo build --release -p streamer
 *
 * 先查摄像头名称:
 *   ffmpeg -list_devices true -f dshow -i dummy 2>&1
 * 把名称填入 CAMERA_NAME 常量
 */
/*!
 * streamer: FFmpeg dshow采集 → libx264编码 → WebRTC推流
 *           内置 axum WebSocket 信令服务器 ws://localhost:8080
 *
 * 编译前（PowerShell）:
 *   $env:FFMPEG_DIR    = "D:\Program Files\ffmpeg-n7.1-latest-win64-gpl-shared-7.1"
 *   $env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
 *   cargo build --release -p streamer
 *
 * 先查摄像头名称:
 *   ffmpeg -list_devices true -f dshow -i dummy 2>&1
 * 把名称填入 CAMERA_NAME 常量
 */

use anyhow::{Context, Result};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
    routing::get,
    Router,
};
use bytes::Bytes;
use ffmpeg_next as ffmpeg;
use ffmpeg_next::{
    codec, dictionary::Owned as AvDict, format, frame, media, packet,
    software::scaling::{context::Context as SwsContext, flag::Flags as SwsFlags},
    util::format::pixel::Pixel,
    Rational,
};
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};
use tokio::sync::broadcast;
use tracing::{error, info};
use uuid::Uuid;
use webrtc::{
    api::{
        interceptor_registry::register_default_interceptors,
        media_engine::{MediaEngine, MIME_TYPE_H264},
        APIBuilder,
    },
    ice_transport::ice_server::RTCIceServer,
    interceptor::registry::Registry,
    media::Sample,
    peer_connection::{
        configuration::RTCConfiguration,
        peer_connection_state::RTCPeerConnectionState,
        sdp::session_description::RTCSessionDescription,
    },
    // 修正：正确的 RtpCodecType 路径
    rtp_transceiver::rtp_codec::{
        RTCRtpCodecCapability, RTCRtpCodecParameters, RTPCodecType,
    },
    track::track_local::{track_local_static_sample::TrackLocalStaticSample, TrackLocal},
};

/// 修改为你的摄像头名称（通过 ffmpeg -list_devices 查询）
/// 例如: "Integrated Camera" 或 "USB2.0 HD UVC WebCam"
const CAMERA_NAME: &str = "USB2.0 PC CAMERA";

// ==================== 信令消息 ====================

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
enum SignalMsg {
    Offer { sdp: String },
    Answer { sdp: String },
    IceCandidate {
        candidate: String,
        sdp_mid: Option<String>,
        sdp_m_line_index: Option<u16>,
    },
}

// ==================== 应用状态 ====================

struct AppState {
    frame_tx: broadcast::Sender<Bytes>,
    api: webrtc::api::API,
    config: RTCConfiguration,
}

// ==================== 主函数 ====================

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::init();
    ffmpeg::init().context("FFmpeg init 失败，检查 FFMPEG_DIR 环境变量")?;

    let (frame_tx, _) = broadcast::channel::<Bytes>(4);

    // ---- 构建 WebRTC API ----
    let mut me = MediaEngine::default();
    me.register_codec(
        RTCRtpCodecParameters {
            capability: RTCRtpCodecCapability {
                mime_type: MIME_TYPE_H264.to_owned(),
                clock_rate: 90000,
                channels: 0,
                sdp_fmtp_line:
                    "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42001f"
                        .to_owned(),
                rtcp_feedback: vec![],
            },
            payload_type: 102,
            ..Default::default()
        },
        RTPCodecType::Video, // ✅ 修正：RtpCodecType 已在 use 中正确引入
    )?;

    let mut registry = Registry::new();
    registry = register_default_interceptors(registry, &mut me)?;
    let api = APIBuilder::new()
        .with_media_engine(me)
        .with_interceptor_registry(registry)
        .build();

    let config = RTCConfiguration {
        ice_servers: vec![], // 本机内通信，不需要STUN
        ..Default::default()
    };

    let state = Arc::new(AppState {
        frame_tx: frame_tx.clone(),
        api,
        config,
    });

    let tx_clone = frame_tx.clone();
    std::thread::spawn(move || {
        if let Err(e) = capture_and_encode(tx_clone) {
            error!("采集线程错误: {:?}", e);
        }
    });

    let app = Router::new()
        .route("/ws", get(ws_handler))
        .route("/", get(serve_index))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    info!("✅ 信令服务器已启动: http://localhost:8080");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn serve_index() -> impl IntoResponse {
    axum::response::Html(include_str!("../index.html"))
}

// ==================== 采集 + 编码 ====================

fn capture_and_encode(tx: broadcast::Sender<Bytes>) -> Result<()> {
    // ✅ 修正：ffmpeg-next 7.x 正确的 dshow 打开方式
    // 用 format::input_with_dictionary，在 URL 前加 "dshow://" 或通过 AVFormatContext 设置
    // ffmpeg-next 7.x 的正确 API 是直接用 format::input_with_dictionary
    // URL 格式: "video=摄像头名称"，format context 通过 option 指定输入格式

    let camera_url = format!("video={}", CAMERA_NAME);

    // 不强制指定分辨率/帧率，让 dshow 自动使用摄像头默认值
    // 若需要指定，先用 ffmpeg -f dshow -list_options true -i "video=USB2.0 PC CAMERA" 查询支持的格式
    let opts = AvDict::new();

    unsafe { open_dshow_camera(&camera_url, opts, tx) }
}

/// 通过 unsafe FFI 直接设置 dshow 输入格式，这是 ffmpeg-next 7.x 打开 dshow 的可靠方法
unsafe fn open_dshow_camera(
    camera_url: &str,
    mut opts: AvDict,
    tx: broadcast::Sender<Bytes>,
) -> Result<()> {
    use ffmpeg_next::ffi;
    use std::ffi::CString;

    // 找 dshow 输入格式
    let dshow_name = CString::new("dshow").unwrap();
    let ifmt = ffi::av_find_input_format(dshow_name.as_ptr());
    if ifmt.is_null() {
        anyhow::bail!("找不到 dshow 格式，确认 FFmpeg 为 Windows 版本");
    }

    // 打开输入
    let url = CString::new(camera_url).unwrap();
    let mut ps: *mut ffi::AVFormatContext = std::ptr::null_mut();
    let mut raw_opts = opts.as_mut_ptr();

    let ret = ffi::avformat_open_input(
        &mut ps,
        url.as_ptr(),
        ifmt,
        &mut raw_opts,
    );

    if ret < 0 {
        anyhow::bail!(
            "打开摄像头失败 ({}): {}\n请先运行: ffmpeg -list_devices true -f dshow -i dummy",
            ret,
            camera_url
        );
    }

    // 包装为 ffmpeg-next 的 Input
    let mut ictx = format::context::Input::wrap(ps);
    // avformat_find_stream_info 已在 open_input 内部调用，无需再次调用

    // 找视频流
    let video_idx = ictx
        .streams()
        .best(media::Type::Video)
        .context("没有视频流")?
        .index();

    // 解码器
    let dec_params = ictx.stream(video_idx).unwrap().parameters();
    let dec_codec_ctx = codec::context::Context::from_parameters(dec_params)?;
    let mut decoder = dec_codec_ctx.decoder().video()?;

    let src_w = decoder.width();
    let src_h = decoder.height();
    let src_fmt = decoder.format();
    info!("摄像头: {}x{} 格式: {:?}", src_w, src_h, src_fmt);

    // libx264 编码器
    let enc_codec = ffmpeg_next::encoder::find_by_name("libx264")
        .context("libx264 未找到，确认 FFmpeg 为 GPL 版本")?;
    let mut enc_ctx = codec::context::Context::new_with_codec(enc_codec);
    let mut enc_video = enc_ctx.encoder().video()?;

    enc_video.set_width(src_w);
    enc_video.set_height(src_h);
    enc_video.set_format(Pixel::YUV420P);
    enc_video.set_time_base(Rational::new(1, 90000));
    enc_video.set_frame_rate(Some(Rational::new(30, 1)));
    enc_video.set_bit_rate(2_000_000);

    let mut enc_opts = AvDict::new();
    enc_opts.set("preset", "ultrafast");
    enc_opts.set("tune", "zerolatency");
    enc_opts.set("profile", "baseline");
    enc_opts.set("g", "30");
    enc_opts.set("bf", "0");
    // 每个关键帧前都带 SPS/PPS，用两种方式确保
    enc_opts.set("x264-params", "repeat-headers=1:annexb=1:force-cfr=1");

    let mut encoder = enc_video.open_with(enc_opts)?;

    // 像素格式转换
    let mut sws = SwsContext::get(
        src_fmt, src_w, src_h,
        Pixel::YUV420P, src_w, src_h,
        SwsFlags::BILINEAR,
    )?;

    let mut dec_frame = frame::Video::empty();
    let mut yuv_frame = frame::Video::new(Pixel::YUV420P, src_w, src_h);
    let mut pts: i64 = 0;
    let pts_step: i64 = 90000 / 30;

    info!("开始采集...");

    for (stream, packet) in ictx.packets() {
        if stream.index() != video_idx {
            continue;
        }
        decoder.send_packet(&packet)?;
        while decoder.receive_frame(&mut dec_frame).is_ok() {
            sws.run(&dec_frame, &mut yuv_frame)?;
            yuv_frame.set_pts(Some(pts));
            pts += pts_step;

            encoder.send_frame(&yuv_frame)?;
            let mut enc_pkt = packet::Packet::empty();
            while encoder.receive_packet(&mut enc_pkt).is_ok() {
                if let Some(data) = enc_pkt.data() {
                    let _ = tx.send(Bytes::copy_from_slice(data));
                }
            }
        }
    }

    Ok(())
}

// ==================== WebSocket 信令处理 ====================

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_peer(socket, state))
}

async fn handle_peer(mut socket: WebSocket, state: Arc<AppState>) {
    let id = Uuid::new_v4();
    info!("新订阅者: {}", id);

    let video_track = Arc::new(TrackLocalStaticSample::new(
        RTCRtpCodecCapability {
            mime_type: MIME_TYPE_H264.to_owned(),
            clock_rate: 90000,
            sdp_fmtp_line:
                "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42001f"
                    .to_owned(),
            ..Default::default()
        },
        format!("video-{}", id),
        "webrtc-cam".to_owned(),
    ));

    let pc = match state.api.new_peer_connection(state.config.clone()).await {
        Ok(p) => Arc::new(p),
        Err(e) => { error!("创建PC失败: {}", e); return; }
    };

    let track: Arc<dyn TrackLocal + Send + Sync> = video_track.clone();
    
    // 【修复点】捕获 rtp_sender 
    let rtp_sender = match pc.add_track(track).await {
        Ok(sender) => sender,
        Err(e) => { error!("add_track 失败: {}", e); return; }
    };

    // 【修复点】启动一个后台任务消耗客户端发来的 RTCP 反馈包（防止SRTP缓冲区满崩溃）
    tokio::spawn(async move {
        let mut rtcp_buf = vec![0u8; 1500];
        while let Ok((_, _)) = rtp_sender.read(&mut rtcp_buf).await {
            // 这里我们不需要处理接收报告(Receiver Reports)或PLI，直接消耗并丢弃即可。
        }
    });

    pc.on_peer_connection_state_change(Box::new(move |s: RTCPeerConnectionState| {
        info!("[{}] 状态: {:?}", id, s);
        Box::pin(async {})
    }));

    let offer = match pc.create_offer(None).await {
        Ok(o) => o,
        Err(e) => { error!("create_offer 失败: {}", e); return; }
    };
    if let Err(e) = pc.set_local_description(offer).await {
        error!("set_local_description 失败: {}", e); return;
    }

    tokio::time::sleep(Duration::from_millis(300)).await;
    let local_desc = pc.local_description().await.unwrap();
    let offer_msg = serde_json::to_string(&SignalMsg::Offer { sdp: local_desc.sdp }).unwrap();
    if socket.send(Message::Text(offer_msg)).await.is_err() { return; }

    loop {
        match socket.recv().await {
            Some(Ok(Message::Text(text))) => {
                if let Ok(SignalMsg::Answer { sdp }) = serde_json::from_str(&text) {
                    let answer = RTCSessionDescription::answer(sdp).unwrap();
                    if let Err(e) = pc.set_remote_description(answer).await {
                        error!("set_remote_description 失败: {}", e); return;
                    }
                    info!("✅ [{}] 连接建立", id);
                    break;
                }
            }
            None | Some(Err(_)) => return,
            _ => {}
        }
    }

    let mut frame_rx = state.frame_tx.subscribe();
    let track_clone = video_track.clone();
    let push_task = tokio::spawn(async move {
        loop {
            match frame_rx.recv().await {
                Ok(data) => {
                    let sample = Sample {
                        data,
                        duration: Duration::from_millis(33),
                        ..Default::default()
                    };
                    if track_clone.write_sample(&sample).await.is_err() { break; }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
    });

    while let Some(Ok(_)) = socket.recv().await {}
    push_task.abort();
    let _ = pc.close().await;
    info!("[{}] 断开", id);
}