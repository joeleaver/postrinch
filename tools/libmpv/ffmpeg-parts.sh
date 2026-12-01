# shellcheck shell=bash
# What is built into ffmpeg: the formats people post and nothing else. Every
# part is LGPL or freer; --enable-gpl and --enable-nonfree stay off.
DEMUXERS=mov,matroska,avi,flv,mpegts,mpegps,asf,ogg,mp3,aac,flac,wav,w64,aiff,caf,amr,ac3,eac3,gif,apng,webvtt,srt,ass
DECODERS=h264,hevc,vp8,vp9,libdav1d,mpeg4,h263,h263p,mpeg1video,mpeg2video,theora,vp6f,flv,wmv1,wmv2,wmv3,vc1,msmpeg4v2,msmpeg4v3,prores,mjpeg,png,apng,gif,webp
DECODERS+=,aac,aac_latm,mp3float,mp2float,opus,vorbis,flac,alac,ac3,eac3,amrnb,amrwb,wmav1,wmav2,wmapro
DECODERS+=,pcm_s16le,pcm_s16be,pcm_s24le,pcm_s24be,pcm_s32le,pcm_s32be,pcm_f32le,pcm_f32be,pcm_f64le,pcm_s8,pcm_u8,pcm_alaw,pcm_mulaw,adpcm_ima_wav,adpcm_ms,adpcm_ima_qt
DECODERS+=,ass,ssa,subrip,srt,movtext,webvtt,text
PARSERS=aac,aac_latm,ac3,amr,av1,flac,gif,h263,h264,hevc,mjpeg,mpeg4video,mpegaudio,mpegvideo,opus,png,prores,vc1,vorbis,vp3,vp8,vp9,webp
BSFS=aac_adtstoasc,av1_frame_merge,av1_frame_split,extract_extradata,h264_mp4toannexb,hevc_mp4toannexb,mpeg4_unpack_bframes,null,vp9_raw_reorder,vp9_superframe_split
# What mpv puts in by itself: format and speed changes, rotation (phone
# videos) and deinterlacing. (The buffer filters are always there.)
FILTERS=aformat,anull,aresample,atempo,bwdif,crop,format,hflip,null,rotate,scale,transpose,vflip,yadif
