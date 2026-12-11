//! The services that run next to the robot, bundled for the web server.

use crate::mqtt::MqttController;
use crate::network_advertisement::NetworkAdvertisementManager;
use crate::ntp::NtpClient;
use crate::phoenix::PhoenixManager;
use crate::scheduler::Scheduler;
use crate::updater::Updater;
use crate::valetudo_helper::ValetudoHelper;
use std::sync::Arc;

#[derive(Clone)]
pub struct Services {
    pub valetudo_helper: Arc<ValetudoHelper>,
    pub phoenix: Arc<PhoenixManager>,
    pub ntp_client: Arc<NtpClient>,
    pub updater: Arc<Updater>,
    pub mqtt: MqttController,
    pub network_advertisement: Arc<NetworkAdvertisementManager>,
    pub scheduler: Arc<Scheduler>,
}
