sap.ui.define([
  "sap/ui/core/mvc/Controller",
  "sap/m/MessageToast"
], function(Controller, MessageToast) {
  "use strict";
  return sap.ui.controller("com.example.controller.Legacy", {
    onInit: function() {
      MessageToast.show("ready");
    },
    onPress: function() {
      this.getView().getModel().read("/Items");
    }
  });
});
