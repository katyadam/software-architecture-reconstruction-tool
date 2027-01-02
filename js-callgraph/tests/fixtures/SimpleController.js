sap.ui.define([
  "sap/ui/core/mvc/Controller",
  "sap/ui/model/odata/v2/ODataModel"
], function(Controller, ODataModel) {
  "use strict";
  return Controller.extend("com.example.controller.Simple", {
    onInit: function() {
      this._model = this.getView().getModel();
      this._model.read("/Products");
    },
    onPress: function() {
      ODataModel.create("/Orders", { id: 1 });
    }
  });
});
