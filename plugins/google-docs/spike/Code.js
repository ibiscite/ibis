// SPDX-License-Identifier: MIT
function onOpen() {
  DocumentApp.getUi().createMenu("Ibis").addItem("Ping", "showPing").addToUi();
}
function showPing() {
  DocumentApp.getUi().showSidebar(HtmlService.createHtmlOutputFromFile("Ping").setTitle("Ibis"));
}
