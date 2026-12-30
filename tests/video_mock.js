// Offline substitute for the IFrame API. No network or media is opened.
const YT = { Player: function(_, cfg) {
    let state = -1, time = 0, volume = 0, muted = false;
    this.getVideoData = () => ({video_id:cfg.videoId});
    this.getPlayerState = () => state;
    this.getCurrentTime = () => time;
    this.getVolume = () => volume;
    this.setVolume = value => volume = value;
    this.isMuted = () => muted;
    this.mute = () => muted = true;
    this.unMute = () => muted = false;
    this.seekTo = value => time = value + 0.25;
    this.playVideo = () => cfg.events.onStateChange({data:state=1});
    this.pauseVideo = () => cfg.events.onStateChange({data:state=2});
    this.loadVideoById = obj => { time = obj.startSeconds; this.playVideo(); };
    setTimeout(cfg.events.onReady, 1);
}};
onYouTubeIframeAPIReady();
